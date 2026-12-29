//! Differential fuzzer for Nozomi's standard library against Rust's `std`
//! (and `serde_json` in a standalone test package), plus exact-once `Drop`
//! checking across panics and early `break`, and Miri / `nozomi run` checks.
//!
//! Environment variables:
//! - `NOZOMI_FUZZ_SEED`: starting seed (default `1`)
//! - `NOZOMI_FUZZ_BATCHES`: number of sequences (default small, < 30s total)
//! - `NOZOMI_FUZZ_SECONDS`: run continuously with incrementing seeds for this many seconds
//! - `NOZOMI_FUZZ_CONTINUE`: keep going after a find and report all distinct finds

mod common;

use common::{setting, Rng};
use nozomi_compiler::build::{build, check_to_run, BuildError, ToRun};
use nozomi_compiler::disk::for_test;
use nozomi_compiler::eval::{run_checked, Output};
use nozomi_compiler::export::to_crate;
use nozomi_compiler::miri;
use std::collections::{BTreeMap, BinaryHeap, VecDeque};
use std::process::Command;
use std::time::{Duration, Instant};

const DEFAULT_SEED: u64 = 1;
const BOUNDARY_SIZES: &[usize] = &[0, 1, 2, 7, 8, 9, 15, 16, 17, 31, 32, 33, 63, 64, 65];

fn show_build_err(e: BuildError) -> String {
    match e {
        BuildError::Tool(m) | BuildError::Elsewhere(m) => m,
        BuildError::Program(errs, sources) => errs
            .iter()
            .map(|e| format!("{}: error[{}]: {}", sources.place(&e.span), e.code, e.message))
            .collect::<Vec<_>>()
            .join("\n"),
    }
}

/// Delta-debug a failing list of command lines until minimal (within `budget`).
fn shrink_lines(lines: Vec<String>, budget: Duration, mut still_fails: impl FnMut(&[String]) -> bool) -> Vec<String> {
    let deadline = Instant::now() + budget;
    let mut best = lines;
    let mut chunk = (best.len() / 2).max(1);
    while chunk > 0 && Instant::now() < deadline {
        let mut at = 0;
        while at < best.len() && Instant::now() < deadline {
            let end = (at + chunk).min(best.len());
            let mut cand = best.clone();
            cand.drain(at..end);
            if !cand.is_empty() && still_fails(&cand) {
                best = cand;
            } else {
                at += chunk;
            }
        }
        chunk /= 2;
    }
    best
}

// ===========================================================================
// 1. Collections & String differential fuzzer against Rust's std
// ===========================================================================

/// Single Nozomi driver program built once; reads operation lines from a file
/// and prints one answer line per operation.
const COLLECTIONS_DRIVER: &str = r##"use Nozomi.SortedMap
use Nozomi.Deque
use Nozomi.Heap

let fmt_opt_i32 (o: i32?) : String =
  match o with
    | Some v -> "S:#{v}"
    | None -> "N"

let fmt_opt_usize (o: usize?) : String =
  match o with
    | Some v -> "S:#{v}"
    | None -> "N"

let fmt_opt_pair (o: (i32, i32)?) : String =
  match o with
    | Some (a, b) -> "S:#{a}=#{b}"
    | None -> "N"

let fmt_opt_ref_pair (o: (&i32, &i32)?) : String =
  match o with
    | Some (a, b) -> "S:#{a}=#{b}"
    | None -> "N"

let fmt_opt_str (o: &String?) : String =
  match o with
    | Some s -> "S:#{s}"
    | None -> "N"

let fmt_vec_i32 (xs: &Vector<i32>) : String =
  let mut parts: Vector<String> = []
  for x in xs
    parts.push "#{x}"
  parts.join ","

let fmt_vec_ref_str (xs: &Vector<&String>) : String =
  let mut parts: Vector<String> = []
  for s in xs
    parts.push s.clone
  parts.join "|"

let unescape (s: &String) : String =
  s.replace "\\n" "\n" |> .replace "\\r" "\r" |> .replace "\\t" "\t" |> .replace "\\s" " "

let main (path: String) =
  let content = try Fs.read path
  let mut v: Vector<i32> = []
  let mut m: Map<String, i32> = Map.new
  let mut st: Set<String> = Set.new
  let mut sm: SortedMap<i32, i32> = SortedMap.new
  let mut dq: Deque<i32> = Deque.new
  let mut hp: Heap<i32> = Heap.new
  let mut tx: String = ""

  for line in content.lines
    continue if line.is_empty
    let p = line.split "\t"
    let op = p[0]

    // --- Vector ---
    if op == "v_reset" then
      let cap: usize = p[1].parse.unwrap
      v = Vector.with_capacity cap
      print "ok"
    else if op == "v_filled" then
      let n: usize = p[1].parse.unwrap
      let val_i: i32 = p[2].parse.unwrap
      v = Vector.filled n val_i
      print "#{v.len}"
    else if op == "v_push" then
      let x: i32 = p[1].parse.unwrap
      v.push x
      print "#{v.len}"
    else if op == "v_pop" then
      print (fmt_opt_i32 v.pop)
    else if op == "v_insert" then
      let i: usize = p[1].parse.unwrap
      let x: i32 = p[2].parse.unwrap
      v.insert i x
      print "#{v.len}"
    else if op == "v_remove" then
      let i: usize = p[1].parse.unwrap
      print "#{v.remove i}"
    else if op == "v_swap_remove" then
      let i: usize = p[1].parse.unwrap
      print "#{v.swap_remove i}"
    else if op == "v_swap" then
      let i: usize = p[1].parse.unwrap
      let j: usize = p[2].parse.unwrap
      v.swap i j
      print "ok"
    else if op == "v_truncate" then
      let n: usize = p[1].parse.unwrap
      v.truncate n
      print "#{v.len}"
    else if op == "v_clear" then
      v.clear
      print "#{v.is_empty}"
    else if op == "v_reverse" then
      v.reverse
      print (fmt_vec_i32 v)
    else if op == "v_sort" then
      v.sort
      print (fmt_vec_i32 v)
    else if op == "v_dedup" then
      v.dedup
      print (fmt_vec_i32 v)
    else if op == "v_retain_even" then
      v.retain (fun x -> x % 2 == 0)
      print (fmt_vec_i32 v)
    else if op == "v_split_off" then
      let at: usize = p[1].parse.unwrap
      let tail = v.split_off at
      print "#{fmt_vec_i32 v}|#{fmt_vec_i32 tail}"
    else if op == "v_fill" then
      let x: i32 = p[1].parse.unwrap
      v.fill x
      print (fmt_vec_i32 v)
    else if op == "v_extend" then
      let n: usize = p[1].parse.unwrap
      let val_i: i32 = p[2].parse.unwrap
      let extra = Vector.filled n val_i
      v.extend extra
      print "#{v.len}"
    else if op == "v_query" then
      let idx: usize = p[1].parse.unwrap
      let needle: i32 = p[2].parse.unwrap
      let k: usize = p[3].parse.unwrap
      let f_s = fmt_opt_i32 (v.first.map (fun x -> x))
      let l_s = fmt_opt_i32 (v.last.map (fun x -> x))
      let g_s = fmt_opt_i32 (v.get idx |> .map (fun x -> x))
      let mn_s = fmt_opt_i32 (v.min.map (fun x -> x))
      let mx_s = fmt_opt_i32 (v.max.map (fun x -> x))
      let top_s = fmt_vec_i32 (v.top k)
      let take_s = fmt_vec_i32 (v.take k)
      let skip_s = fmt_vec_i32 (v.skip k)
      print "#{v.len};#{v.is_empty};#{v.is_sorted};#{v.contains needle};#{f_s};#{l_s};#{g_s};#{mn_s};#{mx_s};#{top_s};#{take_s};#{skip_s}"
    else if op == "v_dump" then
      print (fmt_vec_i32 v)

    // --- Map ---
    else if op == "m_clear" then
      m.clear
      print "#{m.len}:#{m.is_empty}"
    else if op == "m_insert" then
      let k = p[1].clone
      let val_i: i32 = p[2].parse.unwrap
      print (fmt_opt_i32 (m.insert k val_i))
    else if op == "m_remove" then
      print (fmt_opt_i32 (m.remove p[1]))
    else if op == "m_get" then
      print "#{m.contains_key p[1]}:#{fmt_opt_i32 (m.get p[1] |> .map (fun x -> x))}"
    else if op == "m_add" then
      let d: i32 = p[2].parse.unwrap
      m[p[1]] += d
      print "#{fmt_opt_i32 (m.get p[1] |> .map (fun x -> x))}"
    else if op == "m_get_mut" then
      let d: i32 = p[2].parse.unwrap
      if let Some val_r = m.get_mut p[1] then
        val_r += d
      print "#{fmt_opt_i32 (m.get p[1] |> .map (fun x -> x))}"
    else if op == "m_retain_pos" then
      m.retain (fun _ val_r -> val_r > 0)
      print "#{m.len}"
    else if op == "m_top" then
      let k: usize = p[1].parse.unwrap
      let mut parts: Vector<String> = []
      for (key, val_i) in m.top k
        parts.push "#{key}=#{val_i}"
      print (parts.join ",")
    else if op == "m_dump" then
      let mut parts: Vector<String> = []
      for (key, val_i) in m.to_vector
        parts.push "#{key}=#{val_i}"
      print "#{m.len}:#{parts.join ","}"

    // --- Set ---
    else if op == "s_reset" then
      st = Set.new
      print "#{st.is_empty}"
    else if op == "s_insert" then
      print "#{st.insert p[1].clone}"
    else if op == "s_remove" then
      print "#{st.remove p[1]}"
    else if op == "s_contains" then
      print "#{st.contains p[1]}"
    else if op == "s_ops" then
      let other = Set.from ["k0", "k2", "k4"]
      let u = st.union other |> .to_vector
      let i = st.intersection other |> .to_vector
      let d = st.difference other |> .to_vector
      print "#{fmt_vec_ref_str u};#{fmt_vec_ref_str i};#{fmt_vec_ref_str d};#{st.is_subset other}"
    else if op == "s_dump" then
      let xs = st.to_vector
      print "#{st.len}:#{fmt_vec_ref_str xs}"

    // --- SortedMap ---
    else if op == "sm_reset" then
      sm = SortedMap.new
      print "#{sm.is_empty}"
    else if op == "sm_insert" then
      let k: i32 = p[1].parse.unwrap
      let val_i: i32 = p[2].parse.unwrap
      print (fmt_opt_i32 (sm.insert k val_i))
    else if op == "sm_remove" then
      let k: i32 = p[1].parse.unwrap
      print (fmt_opt_i32 (sm.remove k))
    else if op == "sm_add" then
      let k: i32 = p[1].parse.unwrap
      let d: i32 = p[2].parse.unwrap
      sm[k] += d
      print (fmt_opt_i32 (sm.get k |> .map (fun x -> x)))
    else if op == "sm_get" then
      let k: i32 = p[1].parse.unwrap
      print "#{sm.contains_key k}:#{fmt_opt_i32 (sm.get k |> .map (fun x -> x))}"
    else if op == "sm_pop_first" then
      print (fmt_opt_pair sm.pop_first)
    else if op == "sm_pop_last" then
      print (fmt_opt_pair sm.pop_last)
    else if op == "sm_nav" then
      let k: i32 = p[1].parse.unwrap
      let lo: i32 = p[2].parse.unwrap
      let hi: i32 = p[3].parse.unwrap
      let mut bw: Vector<String> = []
      for (bk, bv) in sm.between lo hi
        bw.push "#{bk}=#{bv}"
      let mut st_parts: Vector<String> = []
      for (sk, sv) in sm.starting k
        st_parts.push "#{sk}=#{sv}"
      print "#{fmt_opt_ref_pair sm.first};#{fmt_opt_ref_pair sm.last};#{fmt_opt_ref_pair (sm.before k)};#{fmt_opt_ref_pair (sm.after k)};#{bw.join ","};#{st_parts.join ","}"
    else if op == "sm_dump" then
      let mut parts: Vector<String> = []
      for (key, val_i) in sm.to_vector
        parts.push "#{key}=#{val_i}"
      print "#{sm.len}:#{parts.join ","}"

    // --- Deque ---
    else if op == "dq_reset" then
      dq = Deque.new
      print "#{dq.is_empty}"
    else if op == "dq_pf" then
      let x: i32 = p[1].parse.unwrap
      dq.push_front x
      print "#{dq.len}"
    else if op == "dq_pb" then
      let x: i32 = p[1].parse.unwrap
      dq.push_back x
      print "#{dq.len}"
    else if op == "dq_popf" then
      print (fmt_opt_i32 dq.pop_front)
    else if op == "dq_popb" then
      print (fmt_opt_i32 dq.pop_back)
    else if op == "dq_dump" then
      let mut parts: Vector<String> = []
      for x in dq
        parts.push "#{x}"
      print "#{dq.len}:#{parts.join ","}"

    // --- Heap ---
    else if op == "hp_reset" then
      hp = Heap.new
      print "#{hp.is_empty}"
    else if op == "hp_push" then
      let x: i32 = p[1].parse.unwrap
      hp.push x
      print "#{hp.len}"
    else if op == "hp_pop" then
      print (fmt_opt_i32 hp.pop)

    // --- String ---
    else if op == "t_set" then
      tx = unescape p[1]
      print "#{tx.len}:#{tx.is_empty}:#{tx.chars.count}:#{tx.bytes.len}"
    else if op == "t_push_str" then
      tx.push_str (unescape p[1])
      print "#{tx.len}"
    else if op == "t_clear" then
      tx.clear
      print "#{tx.len}:#{tx.is_empty}"
    else if op == "t_repeat" then
      let n: usize = p[1].parse.unwrap
      let r = tx.repeat n
      print "#{r.len}"
    else if op == "t_query" then
      let sub = unescape p[1]
      let from_i: usize = p[2].parse.unwrap
      let lo: usize = p[3].parse.unwrap
      let hi: usize = p[4].parse.unwrap
      let sp_s = fmt_vec_ref_str (tx.split sub)
      let so_s =
        match tx.split_once sub with
          | Some (a, b) -> "S:#{a}|#{b}"
          | None -> "N"
      let rso_s =
        match tx.rsplit_once sub with
          | Some (a, b) -> "S:#{a}|#{b}"
          | None -> "N"
      let g_s = fmt_opt_str (tx.get (lo..hi))
      print "#{tx.contains sub};#{tx.starts_with sub};#{tx.ends_with sub};#{tx.eq_ignore_case sub};#{fmt_opt_usize (tx.find sub)};#{fmt_opt_usize (tx.find_from from_i sub)};#{g_s};#{so_s};#{rso_s};#{fmt_opt_str (tx.strip_prefix sub)};#{fmt_opt_str (tx.strip_suffix sub)};#{sp_s}"
    else if op == "t_transforms" then
      print "#{tx.trim}|#{tx.trim_start}|#{tx.trim_end}|#{tx.lower}|#{tx.upper}|#{tx.replace "a" "X"}|#{fmt_vec_ref_str tx.words}|#{fmt_vec_ref_str tx.lines}"
    else if op == "sync_check" then
      let n: i32 = p[1].parse.unwrap
      let acc: Mutex<i32> = Mutex.new 0
      par for i in 0i32..n
        let mut g = acc.lock
        g.value += i
      print "#{acc.lock.value}"
"##;

/// Rust reference oracle matching `COLLECTIONS_DRIVER` line for line.
#[derive(Default)]
struct Oracle {
    v: Vec<i32>,
    /// Insertion-ordered map: Vec<(String, i32)>.
    m: Vec<(String, i32)>,
    /// Insertion-ordered set: Vec<String>.
    st: Vec<String>,
    sm: BTreeMap<i32, i32>,
    dq: VecDeque<i32>,
    hp: BinaryHeap<i32>,
    tx: String,
}

fn unescape_rs(s: &str) -> String {
    s.replace("\\n", "\n").replace("\\r", "\r").replace("\\t", "\t").replace("\\s", " ")
}

fn fmt_opt_i32(o: Option<i32>) -> String {
    o.map_or_else(|| "N".into(), |v| format!("S:{v}"))
}

fn fmt_opt_usize(o: Option<usize>) -> String {
    o.map_or_else(|| "N".into(), |v| format!("S:{v}"))
}

fn fmt_opt_pair(o: Option<(i32, i32)>) -> String {
    o.map_or_else(|| "N".into(), |(a, b)| format!("S:{a}={b}"))
}

fn fmt_opt_str(o: Option<&str>) -> String {
    o.map_or_else(|| "N".into(), |s| format!("S:{s}"))
}

fn fmt_vec_i32(xs: &[i32]) -> String {
    xs.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",")
}

impl Oracle {
    fn step(&mut self, line: &str) -> String {
        let p: Vec<&str> = line.split('\t').collect();
        match p[0] {
            // Vector
            "v_reset" => {
                self.v = Vec::with_capacity(p[1].parse().unwrap());
                "ok".into()
            }
            "v_filled" => {
                let n: usize = p[1].parse().unwrap();
                let val_i: i32 = p[2].parse().unwrap();
                self.v = vec![val_i; n];
                self.v.len().to_string()
            }
            "v_push" => {
                self.v.push(p[1].parse().unwrap());
                self.v.len().to_string()
            }
            "v_pop" => fmt_opt_i32(self.v.pop()),
            "v_insert" => {
                self.v.insert(p[1].parse().unwrap(), p[2].parse().unwrap());
                self.v.len().to_string()
            }
            "v_remove" => self.v.remove(p[1].parse().unwrap()).to_string(),
            "v_swap_remove" => self.v.swap_remove(p[1].parse().unwrap()).to_string(),
            "v_swap" => {
                self.v.swap(p[1].parse().unwrap(), p[2].parse().unwrap());
                "ok".into()
            }
            "v_truncate" => {
                self.v.truncate(p[1].parse().unwrap());
                self.v.len().to_string()
            }
            "v_clear" => {
                self.v.clear();
                self.v.is_empty().to_string()
            }
            "v_reverse" => {
                self.v.reverse();
                fmt_vec_i32(&self.v)
            }
            "v_sort" => {
                self.v.sort();
                fmt_vec_i32(&self.v)
            }
            "v_dedup" => {
                self.v.dedup();
                fmt_vec_i32(&self.v)
            }
            "v_retain_even" => {
                self.v.retain(|x| x % 2 == 0);
                fmt_vec_i32(&self.v)
            }
            "v_split_off" => {
                let tail = self.v.split_off(p[1].parse().unwrap());
                format!("{}|{}", fmt_vec_i32(&self.v), fmt_vec_i32(&tail))
            }
            "v_fill" => {
                self.v.fill(p[1].parse().unwrap());
                fmt_vec_i32(&self.v)
            }
            "v_extend" => {
                let n: usize = p[1].parse().unwrap();
                let val_i: i32 = p[2].parse().unwrap();
                self.v.extend(std::iter::repeat_n(val_i, n));
                self.v.len().to_string()
            }
            "v_query" => {
                let idx: usize = p[1].parse().unwrap();
                let needle: i32 = p[2].parse().unwrap();
                let k: usize = p[3].parse().unwrap();
                let mut top = self.v.clone();
                top.sort_by(|a, b| b.cmp(a));
                top.truncate(k);
                let take: Vec<i32> = self.v.iter().copied().take(k).collect();
                let skip: Vec<i32> = self.v.iter().copied().skip(k).collect();
                format!(
                    "{};{};{};{};{};{};{};{};{};{};{};{}",
                    self.v.len(),
                    self.v.is_empty(),
                    self.v.is_sorted(),
                    self.v.contains(&needle),
                    fmt_opt_i32(self.v.first().copied()),
                    fmt_opt_i32(self.v.last().copied()),
                    fmt_opt_i32(self.v.get(idx).copied()),
                    fmt_opt_i32(self.v.iter().copied().min()),
                    fmt_opt_i32(self.v.iter().copied().max()),
                    fmt_vec_i32(&top),
                    fmt_vec_i32(&take),
                    fmt_vec_i32(&skip),
                )
            }
            "v_dump" => fmt_vec_i32(&self.v),

            // Map (insertion-ordered)
            "m_clear" => {
                self.m.clear();
                format!("{}:{}", self.m.len(), self.m.is_empty())
            }
            "m_insert" => {
                let k = p[1].to_string();
                let v: i32 = p[2].parse().unwrap();
                if let Some(entry) = self.m.iter_mut().find(|(ek, _)| *ek == k) {
                    let old = std::mem::replace(&mut entry.1, v);
                    fmt_opt_i32(Some(old))
                } else {
                    self.m.push((k, v));
                    fmt_opt_i32(None)
                }
            }
            "m_remove" => {
                if let Some(pos) = self.m.iter().position(|(ek, _)| ek == p[1]) {
                    let (_, old) = self.m.remove(pos);
                    fmt_opt_i32(Some(old))
                } else {
                    fmt_opt_i32(None)
                }
            }
            "m_get" => {
                let got = self.m.iter().find(|(ek, _)| ek == p[1]).map(|(_, v)| *v);
                format!("{}:{}", got.is_some(), fmt_opt_i32(got))
            }
            "m_add" => {
                let d: i32 = p[2].parse().unwrap();
                if let Some(entry) = self.m.iter_mut().find(|(ek, _)| ek == p[1]) {
                    entry.1 += d;
                    fmt_opt_i32(Some(entry.1))
                } else {
                    self.m.push((p[1].to_string(), d));
                    fmt_opt_i32(Some(d))
                }
            }
            "m_get_mut" => {
                let d: i32 = p[2].parse().unwrap();
                if let Some(entry) = self.m.iter_mut().find(|(ek, _)| ek == p[1]) {
                    entry.1 += d;
                    fmt_opt_i32(Some(entry.1))
                } else {
                    fmt_opt_i32(None)
                }
            }
            "m_retain_pos" => {
                self.m.retain(|(_, v)| *v > 0);
                self.m.len().to_string()
            }
            "m_top" => {
                let k: usize = p[1].parse().unwrap();
                let mut entries: Vec<(usize, &String, i32)> =
                    self.m.iter().enumerate().map(|(i, (ek, ev))| (i, ek, *ev)).collect();
                entries.sort_by(|a, b| b.2.cmp(&a.2).then(a.0.cmp(&b.0)));
                entries.truncate(k);
                entries.into_iter().map(|(_, ek, ev)| format!("{ek}={ev}")).collect::<Vec<_>>().join(",")
            }
            "m_dump" => {
                let parts: Vec<String> = self.m.iter().map(|(k, v)| format!("{k}={v}")).collect();
                format!("{}:{}", self.m.len(), parts.join(","))
            }

            // Set (insertion-ordered)
            "s_reset" => {
                self.st.clear();
                self.st.is_empty().to_string()
            }
            "s_insert" => {
                if self.st.iter().any(|x| x == p[1]) {
                    "false".into()
                } else {
                    self.st.push(p[1].to_string());
                    "true".into()
                }
            }
            "s_remove" => {
                if let Some(pos) = self.st.iter().position(|x| x == p[1]) {
                    self.st.remove(pos);
                    "true".into()
                } else {
                    "false".into()
                }
            }
            "s_contains" => self.st.iter().any(|x| x == p[1]).to_string(),
            "s_ops" => {
                let other = ["k0", "k2", "k4"];
                let mut u: Vec<&str> = self.st.iter().map(String::as_str).collect();
                for o in other {
                    if !u.contains(&o) {
                        u.push(o);
                    }
                }
                let i: Vec<&str> = self.st.iter().map(String::as_str).filter(|x| other.contains(x)).collect();
                let d: Vec<&str> = self.st.iter().map(String::as_str).filter(|x| !other.contains(x)).collect();
                let sub = self.st.iter().all(|x| other.contains(&x.as_str()));
                format!("{};{};{};{sub}", u.join("|"), i.join("|"), d.join("|"))
            }
            "s_dump" => format!("{}:{}", self.st.len(), self.st.join("|")),

            // SortedMap (BTreeMap)
            "sm_reset" => {
                self.sm.clear();
                self.sm.is_empty().to_string()
            }
            "sm_insert" => fmt_opt_i32(self.sm.insert(p[1].parse().unwrap(), p[2].parse().unwrap())),
            "sm_remove" => fmt_opt_i32(self.sm.remove(&p[1].parse().unwrap())),
            "sm_add" => {
                let k: i32 = p[1].parse().unwrap();
                let d: i32 = p[2].parse().unwrap();
                let e = self.sm.entry(k).or_insert(0);
                *e += d;
                fmt_opt_i32(Some(*e))
            }
            "sm_get" => {
                let k: i32 = p[1].parse().unwrap();
                let got = self.sm.get(&k).copied();
                format!("{}:{}", got.is_some(), fmt_opt_i32(got))
            }
            "sm_pop_first" => fmt_opt_pair(self.sm.pop_first()),
            "sm_pop_last" => fmt_opt_pair(self.sm.pop_last()),
            "sm_nav" => {
                let k: i32 = p[1].parse().unwrap();
                let lo: i32 = p[2].parse().unwrap();
                let hi: i32 = p[3].parse().unwrap();
                let first = self.sm.first_key_value().map(|(&a, &b)| (a, b));
                let last = self.sm.last_key_value().map(|(&a, &b)| (a, b));
                let before = self.sm.range(..k).next_back().map(|(&a, &b)| (a, b));
                let after = self
                    .sm
                    .range((std::ops::Bound::Excluded(k), std::ops::Bound::Unbounded))
                    .next()
                    .map(|(&a, &b)| (a, b));
                let bw: Vec<String> =
                    if lo < hi { self.sm.range(lo..hi).map(|(a, b)| format!("{a}={b}")).collect() } else { vec![] };
                let st_parts: Vec<String> = self.sm.range(k..).map(|(a, b)| format!("{a}={b}")).collect();
                format!(
                    "{};{};{};{};{};{}",
                    fmt_opt_pair(first),
                    fmt_opt_pair(last),
                    fmt_opt_pair(before),
                    fmt_opt_pair(after),
                    bw.join(","),
                    st_parts.join(",")
                )
            }
            "sm_dump" => {
                let parts: Vec<String> = self.sm.iter().map(|(k, v)| format!("{k}={v}")).collect();
                format!("{}:{}", self.sm.len(), parts.join(","))
            }

            // Deque
            "dq_reset" => {
                self.dq.clear();
                self.dq.is_empty().to_string()
            }
            "dq_pf" => {
                self.dq.push_front(p[1].parse().unwrap());
                self.dq.len().to_string()
            }
            "dq_pb" => {
                self.dq.push_back(p[1].parse().unwrap());
                self.dq.len().to_string()
            }
            "dq_popf" => fmt_opt_i32(self.dq.pop_front()),
            "dq_popb" => fmt_opt_i32(self.dq.pop_back()),
            "dq_dump" => {
                let parts: Vec<String> = self.dq.iter().map(|x| x.to_string()).collect();
                format!("{}:{}", self.dq.len(), parts.join(","))
            }

            // Heap
            "hp_reset" => {
                self.hp.clear();
                self.hp.is_empty().to_string()
            }
            "hp_push" => {
                self.hp.push(p[1].parse().unwrap());
                self.hp.len().to_string()
            }
            "hp_pop" => fmt_opt_i32(self.hp.pop()),

            // String
            "t_set" => {
                self.tx = unescape_rs(p[1]);
                format!("{}:{}:{}:{}", self.tx.len(), self.tx.is_empty(), self.tx.chars().count(), self.tx.len())
            }
            "t_push_str" => {
                self.tx.push_str(&unescape_rs(p[1]));
                self.tx.len().to_string()
            }
            "t_clear" => {
                self.tx.clear();
                format!("{}:{}", self.tx.len(), self.tx.is_empty())
            }
            "t_repeat" => self.tx.repeat(p[1].parse().unwrap()).len().to_string(),
            "t_query" => {
                let sub = unescape_rs(p[1]);
                let from_i: usize = p[2].parse().unwrap();
                let lo: usize = p[3].parse().unwrap();
                let hi: usize = p[4].parse().unwrap();
                let find_from = if from_i + sub.len() <= self.tx.len() {
                    (from_i..=self.tx.len() - sub.len())
                        .find(|&at| self.tx.as_bytes()[at..].starts_with(sub.as_bytes()))
                } else {
                    None
                };
                let get_s = self.tx.get(lo..hi);
                let so_s = self.tx.split_once(&sub).map_or_else(|| "N".into(), |(a, b)| format!("S:{a}|{b}"));
                let rso_s = self.tx.rsplit_once(&sub).map_or_else(|| "N".into(), |(a, b)| format!("S:{a}|{b}"));
                let sp_s = self.tx.split(&sub).collect::<Vec<_>>().join("|");
                format!(
                    "{};{};{};{};{};{};{};{};{};{};{};{}",
                    self.tx.contains(&sub),
                    self.tx.starts_with(&sub),
                    self.tx.ends_with(&sub),
                    self.tx.eq_ignore_ascii_case(&sub),
                    fmt_opt_usize(self.tx.find(&sub)),
                    fmt_opt_usize(find_from),
                    fmt_opt_str(get_s),
                    so_s,
                    rso_s,
                    fmt_opt_str(self.tx.strip_prefix(&sub)),
                    fmt_opt_str(self.tx.strip_suffix(&sub)),
                    sp_s
                )
            }
            "t_transforms" => {
                let words: Vec<&str> = self.tx.split_whitespace().collect();
                let lines: Vec<&str> = self.tx.lines().collect();
                format!(
                    "{}|{}|{}|{}|{}|{}|{}|{}",
                    self.tx.trim(),
                    self.tx.trim_start(),
                    self.tx.trim_end(),
                    self.tx.to_lowercase(),
                    self.tx.to_uppercase(),
                    self.tx.replace('a', "X"),
                    words.join("|"),
                    lines.join("|")
                )
            }
            "sync_check" => {
                let n: i32 = p[1].parse().unwrap();
                let sum: i32 = (0..n).sum();
                sum.to_string()
            }
            other => panic!("unknown op {other}"),
        }
    }

    fn run_all(&mut self, ops: &[String]) -> String {
        let mut out = String::new();
        for op in ops {
            out.push_str(&self.step(op));
            out.push('\n');
        }
        out
    }
}

/// Generate a random sequence of collection + string operations with boundary sizes.
fn gen_collection_ops(seed: u64) -> Vec<String> {
    let mut rng = Rng::from_seed(seed);
    let mut ops = Vec::new();
    let mut v_len: usize;

    // 1. Vector ops (including growth boundaries)
    let init_n = *rng.pick(BOUNDARY_SIZES);
    if rng.chance(1, 2) {
        ops.push(format!("v_reset\t{init_n}"));
        v_len = 0;
    } else {
        let fill_v = (rng.below(11) as i32) - 5;
        ops.push(format!("v_filled\t{init_n}\t{fill_v}"));
        v_len = init_n;
    }
    for _ in 0..35 {
        match rng.below(16) {
            0..=3 => {
                let x = (rng.below(21) as i32) - 10;
                ops.push(format!("v_push\t{x}"));
                v_len += 1;
            }
            4 => {
                ops.push("v_pop".into());
                v_len = v_len.saturating_sub(1);
            }
            5 => {
                let i = rng.below(v_len + 1);
                let x = (rng.below(21) as i32) - 10;
                ops.push(format!("v_insert\t{i}\t{x}"));
                v_len += 1;
            }
            6 if v_len > 0 => {
                let i = rng.below(v_len);
                ops.push(format!("v_remove\t{i}"));
                v_len -= 1;
            }
            7 if v_len > 0 => {
                let i = rng.below(v_len);
                ops.push(format!("v_swap_remove\t{i}"));
                v_len -= 1;
            }
            8 if v_len > 0 => {
                let i = rng.below(v_len);
                let j = rng.below(v_len);
                ops.push(format!("v_swap\t{i}\t{j}"));
            }
            9 => {
                let n = rng.below(v_len + 3);
                ops.push(format!("v_truncate\t{n}"));
                v_len = v_len.min(n);
            }
            10 => ops.push("v_reverse".into()),
            11 => ops.push("v_sort".into()),
            12 => {
                let at = rng.below(v_len + 1);
                ops.push(format!("v_split_off\t{at}"));
                v_len = at;
            }
            13 => {
                let add = *rng.pick(&[0usize, 1, 7, 8, 9, 16]);
                let x = (rng.below(9) as i32) - 4;
                ops.push(format!("v_extend\t{add}\t{x}"));
                v_len += add;
            }
            14 => {
                let idx = rng.below(v_len + 2);
                let needle = (rng.below(11) as i32) - 5;
                let k = rng.below(5);
                ops.push(format!("v_query\t{idx}\t{needle}\t{k}"));
            }
            _ => {
                if rng.chance(1, 2) {
                    ops.push("v_dedup".into());
                    // Reset tracked v_len via dump + clear or conservative bound:
                    ops.push("v_clear".into());
                    v_len = 0;
                } else {
                    ops.push("v_retain_even".into());
                    ops.push("v_clear".into());
                    v_len = 0;
                }
            }
        }
    }
    ops.push("v_dump".into());

    // 2. Map ops (growth past 8, 16, 32, 64, removes, retains, top)
    ops.push("m_clear".into());
    let key_space = *rng.pick(&[6usize, 12, 36, 70]);
    for _ in 0..45 {
        let k = format!("k{}", rng.below(key_space));
        match rng.below(9) {
            0..=2 => ops.push(format!("m_insert\t{k}\t{}", (rng.below(21) as i32) - 10)),
            3 => ops.push(format!("m_remove\t{k}")),
            4 => ops.push(format!("m_get\t{k}")),
            5 => ops.push(format!("m_add\t{k}\t{}", (rng.below(9) as i32) - 4)),
            6 => ops.push(format!("m_get_mut\t{k}\t{}", (rng.below(9) as i32) - 4)),
            7 => ops.push("m_retain_pos".into()),
            _ => ops.push(format!("m_top\t{}", rng.below(5))),
        }
    }
    ops.push("m_dump".into());

    // 3. Set ops
    ops.push("s_reset".into());
    for _ in 0..25 {
        let k = format!("k{}", rng.below(12));
        match rng.below(4) {
            0 | 1 => ops.push(format!("s_insert\t{k}")),
            2 => ops.push(format!("s_remove\t{k}")),
            _ => ops.push(format!("s_contains\t{k}")),
        }
    }
    ops.push("s_ops".into());
    ops.push("s_dump".into());

    // 4. SortedMap ops (B-tree splits at >31 keys and merges on remove)
    ops.push("sm_reset".into());
    let sm_count = *rng.pick(&[10usize, 32, 40, 68]);
    for _ in 0..sm_count {
        let k = (rng.below(90) as i32) - 45;
        let v = (rng.below(21) as i32) - 10;
        if rng.chance(3, 4) {
            ops.push(format!("sm_insert\t{k}\t{v}"));
        } else {
            ops.push(format!("sm_add\t{k}\t{v}"));
        }
    }
    for _ in 0..20 {
        let k = (rng.below(90) as i32) - 45;
        match rng.below(6) {
            0 | 1 => ops.push(format!("sm_remove\t{k}")),
            2 => ops.push(format!("sm_get\t{k}")),
            3 => ops.push("sm_pop_first".into()),
            4 => ops.push("sm_pop_last".into()),
            _ => {
                let lo = (rng.below(60) as i32) - 30;
                let hi = lo + (rng.below(40) as i32);
                ops.push(format!("sm_nav\t{k}\t{lo}\t{hi}"));
            }
        }
    }
    ops.push("sm_dump".into());

    // 5. Deque ops
    ops.push("dq_reset".into());
    for _ in 0..30 {
        let x = (rng.below(21) as i32) - 10;
        match rng.below(4) {
            0 => ops.push(format!("dq_pf\t{x}")),
            1 => ops.push(format!("dq_pb\t{x}")),
            2 => ops.push("dq_popf".into()),
            _ => ops.push("dq_popb".into()),
        }
    }
    ops.push("dq_dump".into());

    // 6. Heap ops
    ops.push("hp_reset".into());
    for _ in 0..25 {
        let x = (rng.below(31) as i32) - 15;
        if rng.chance(2, 3) {
            ops.push(format!("hp_push\t{x}"));
        } else {
            ops.push("hp_pop".into());
        }
    }
    for _ in 0..10 {
        ops.push("hp_pop".into());
    }

    // 7. String ops (empty, ASCII, UTF-8, long strings)
    let samples =
        ["", "a", "AbCaBc", "café", "日本語", "a🚄b🚄c", "\\s\\shello\\tworld\\nline2\\r\\n", "a,,b,c,", "straße"];
    let s0 = *rng.pick(&samples);
    ops.push(format!("t_set\t{s0}"));
    let rep = *rng.pick(&[0usize, 1, 8, 16, 65]);
    if rep > 1 && !s0.is_empty() && rng.chance(1, 3) {
        ops.push(format!("t_repeat\t{rep}"));
    }
    for _ in 0..4 {
        let sub = *rng.pick(&["a", "é", "日", "🚄", ",", "A", "hello"]);
        let from_i = rng.below(10);
        let lo = rng.below(8);
        let hi = lo + rng.below(6);
        ops.push(format!("t_query\t{sub}\t{from_i}\t{lo}\t{hi}"));
    }
    ops.push("t_transforms".into());
    ops.push(format!("t_push_str\t{}", rng.pick(&samples)));
    ops.push("t_transforms".into());
    ops.push("t_clear".into());

    // 8. Mutex + par for sanity check
    ops.push(format!("sync_check\t{}", 8 + rng.below(25)));

    ops
}

#[test]
fn fuzz_collections_and_string() {
    let start_seed = setting("NOZOMI_FUZZ_SEED").unwrap_or(DEFAULT_SEED);
    let max_seconds = setting("NOZOMI_FUZZ_SECONDS");
    let count = setting("NOZOMI_FUZZ_BATCHES").map_or(25, |n| n as usize);
    let keep_going = std::env::var("NOZOMI_FUZZ_CONTINUE").is_ok();

    let work = for_test(&format!("fuzz-lib-col-{start_seed}-{}", std::process::id()));
    let bin = work.join("collections_driver");
    build("collections_driver.nz", COLLECTIONS_DRIVER, &work, &bin, false)
        .unwrap_or_else(|e| panic!("failed to build collections driver:\n{}", show_build_err(e)));

    let run_seq = |ops: &[String]| -> Result<(), String> {
        let op_file = work.join("ops.txt");
        std::fs::write(&op_file, ops.join("\n") + "\n").unwrap();
        let expected = Oracle::default().run_all(ops);
        let out = Command::new(&bin).arg(&op_file).output().unwrap();
        if !out.status.success() {
            return Err(format!(
                "driver exited {:?}\nstderr: {}",
                out.status.code(),
                String::from_utf8_lossy(&out.stderr)
            ));
        }
        let got = String::from_utf8_lossy(&out.stdout);
        if got != expected {
            for (idx, (g, e)) in got.lines().zip(expected.lines()).enumerate() {
                if g != e {
                    return Err(format!(
                        "mismatch at op #{idx} (`{}`):\n  nozomi: {g:?}\n  rust:   {e:?}",
                        ops.get(idx).map(String::as_str).unwrap_or("?")
                    ));
                }
            }
            return Err(format!(
                "line count diff: nozomi={} vs rust={}",
                got.lines().count(),
                expected.lines().count()
            ));
        }
        Ok(())
    };

    let started = Instant::now();
    let mut seed = start_seed;
    let mut done = 0usize;
    let mut findings = Vec::new();

    loop {
        if let Some(secs) = max_seconds {
            if started.elapsed() >= Duration::from_secs(secs) {
                break;
            }
        } else if done >= count {
            break;
        }

        let ops = gen_collection_ops(seed);
        if let Err(detail) = run_seq(&ops) {
            let shrunk = shrink_lines(ops, Duration::from_secs(10), |c| run_seq(c).is_err());
            let cmd = format!(
                "NOZOMI_FUZZ_SEED={seed} NOZOMI_FUZZ_BATCHES=1 cargo test -p nozomi_compiler --test fuzz_library fuzz_collections_and_string -- --nocapture"
            );
            let report = format!(
                "=== LIB FIND seed {seed} ===\n{detail}\nRepeat: `{cmd}`\n--- minimal ops ({})\n{}",
                shrunk.len(),
                shrunk.join("\n")
            );
            eprintln!("{report}");
            findings.push(report);
            if !keep_going {
                break;
            }
        }

        seed += 1;
        done += 1;
    }

    let _ = std::fs::remove_dir_all(&work);
    eprintln!(
        "fuzz_collections_and_string ran {done} sequences in {:.1}s, {} finding(s)",
        started.elapsed().as_secs_f64(),
        findings.len()
    );
    assert!(findings.is_empty(), "found {} bug(s):\n\n{}", findings.len(), findings.join("\n\n"));
}

// ===========================================================================
// 2. Exact-once Drop counting across mutations, early `break`, and panics
// ===========================================================================

const DROP_LIB_NZ: &str = r##"use Nozomi.SortedMap
use Nozomi.Deque
use Nozomi.Heap
use Nozomi.Pool
use Nozomi.List

struct Tracker
  counts: Mutex<Vector<u32>>

struct Tracked deriving Clone
  id: usize
  payload: String
  counts: &Mutex<Vector<u32>>

impl Eq for Tracked
  let eq &self other = self.id == other.id

impl Ord for Tracked
  let cmp &self other = self.id.cmp other.id

impl Drop for Tracked
  let drop &mut self =
    let mut g = self.counts.lock
    g.value[self.id] += 1

impl Drop for Tracker
  let drop &mut self =
    let res = self.verify
    if res.starts_with "ok:" then
      print "TRACKER_OK:#{res}"
    else
      print "TRACKER_BAD:#{res}"

impl Tracker
  let new () = Self { counts: Mutex.new [] }

  let make &self (tag: String) : Tracked =
    let mut g = self.counts.lock
    let id = g.value.len
    g.value.push 0
    Tracked { id, payload: "#{tag}-#{id}", counts: &self.counts }

  let verify &self : String =
    let mut g = self.counts.lock
    let mut missing: usize = 0
    let mut double: usize = 0
    for c in g.value
      if c == 0 then missing += 1
      if c > 1 then double += 1
    if missing == 0 && double == 0 then "ok:#{g.value.len}" else "BAD:missing=#{missing},double=#{double},total=#{g.value.len}"

let run_normal (seed: u64) : String =
  let tr = Tracker.new
  let n: usize = usize.from (seed % 40) + 1
  // 1. Vector mutations + break out of moving loop
  let mut xs: Vector<Tracked> = []
  for i in 0..n
    xs.push (tr.make "v")
  if xs.len > 3 then
    _ = xs.remove 1
    _ = xs.swap_remove 0
  xs.insert 0 (tr.make "ins")
  xs.retain (fun t -> t.id % 2 == 0)
  let tail = xs.split_off (xs.len / 2)
  for item in move tail
    break if item.id % 3 == 0
    _ = item.payload.len
  xs.clear
  // 2. Map + break out of moving loop
  let mut mp: Map<String, Tracked> = Map.new
  for i in 0..n
    mp.insert "k#{i}" (tr.make "m")
  _ = mp.remove "k0"
  mp.retain (fun _ t -> t.id % 2 == 1)
  for (_, item) in move mp
    break if item.id % 5 == 0
    _ = item.payload.len
  // 3. SortedMap + Deque + Heap + Pool + List
  let mut sm: SortedMap<i32, Tracked> = SortedMap.new
  for i in 0..n
    sm.insert (i32.truncate_from i) (tr.make "sm")
  _ = sm.pop_first
  _ = sm.pop_last
  _ = sm.remove 2
  drop sm
  let mut dq: Deque<Tracked> = Deque.new
  for i in 0..n
    if i % 2 == 0 then dq.push_front (tr.make "df") else dq.push_back (tr.make "db")
  _ = dq.pop_front
  _ = dq.pop_back
  drop dq
  let mut hp: Heap<Tracked> = Heap.new
  for _ in 0..n
    hp.push (tr.make "h")
  _ = hp.pop
  drop hp
  let mut pl: Pool<Tracked> = Pool.new
  for _ in 0..n
    _ = pl.add (tr.make "p")
  drop pl
  let mut ls: List<Tracked> = List.new
  for _ in 0..n
    ls.push_back (tr.make "l")
  _ = ls.pop_front
  drop ls
  tr.verify

let run_panic_case (case_id: u32) (n: usize) : String =
  let tr = Tracker.new
  if case_id == 0 then
    // Panic inside Vector.sort_with comparator
    let mut xs: Vector<Tracked> = []
    for _ in 0..n
      xs.push (tr.make "sw")
    let mut calls: usize = 0
    xs.sort_with (fun a b ->
      calls += 1
      if calls == 3 then assert false
      b.id.cmp a.id
    )
  else if case_id == 1 then
    // Panic inside Vector.retain callback
    let mut xs: Vector<Tracked> = []
    for _ in 0..n
      xs.push (tr.make "rt")
    let mut calls: usize = 0
    xs.retain (fun t ->
      calls += 1
      if calls == 3 then assert false
      t.id % 2 == 0
    )
  else if case_id == 2 then
    // Panic inside Map.retain callback
    let mut mp: Map<String, Tracked> = Map.new
    for i in 0..n
      mp.insert "k#{i}" (tr.make "mr")
    let mut calls: usize = 0
    mp.retain (fun _ t ->
      calls += 1
      if calls == 3 then assert false
      t.id % 2 == 0
    )
  else
    // Panic inside Vector.map callback
    let mut xs: Vector<Tracked> = []
    for _ in 0..n
      xs.push (tr.make "mp")
    let mut calls: usize = 0
    let _ = xs.map (fun t ->
      calls += 1
      if calls == 3 then assert false
      t.id
    )
  tr.verify
"##;

const DROP_LIB_NZI: &str = r#"val run_normal : u64 -> String
val run_panic_case : u32 -> usize -> String
"#;

#[test]
fn fuzz_drop_and_unwind() {
    let start_seed = setting("NOZOMI_FUZZ_SEED").unwrap_or(DEFAULT_SEED);
    let max_seconds = setting("NOZOMI_FUZZ_SECONDS");
    let count = setting("NOZOMI_FUZZ_BATCHES").map_or(20, |n| n as usize);

    let work = for_test(&format!("fuzz-lib-drop-{start_seed}-{}", std::process::id()));
    let nz_path = work.join("drop_lib.nz");
    let nzi_path = work.join("drop_lib.nzi");
    let crate_dir = work.join("drop_crate");
    std::fs::write(&nz_path, DROP_LIB_NZ).unwrap();
    std::fs::write(&nzi_path, DROP_LIB_NZI).unwrap();

    let made = to_crate(&nz_path.to_string_lossy(), DROP_LIB_NZ, &crate_dir, &work)
        .unwrap_or_else(|e| panic!("to_crate failed:\n{}", show_build_err(e)));
    for (rel, body) in &made.files {
        let p = crate_dir.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, body).unwrap();
    }

    // Build the exported crate + a small Rust harness that catches panics with `catch_unwind`.
    let harness_src = r#"
#[path = "src/lib.rs"]
mod drop_lib;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mode = &args[1];
    let seed: u64 = args[2].parse().unwrap();
    if mode == "normal" {
        let res = drop_lib::run_normal(seed);
        println!("{res}");
    } else {
        let case_id: u32 = args[3].parse().unwrap();
        let n: usize = args[4].parse().unwrap();
        let res = std::panic::catch_unwind(|| drop_lib::run_panic_case(case_id, n));
        match res {
            Ok(s) => println!("no-panic:{s}"),
            Err(_) => println!("caught-panic"),
        }
    }
}
"#;
    let harness_path = crate_dir.join("harness.rs");
    std::fs::write(&harness_path, harness_src).unwrap();
    let bin = work.join("drop_harness");
    let status = Command::new("rustc")
        .args(["--edition=2024", "-O", "-A", "warnings", "-o"])
        .arg(&bin)
        .arg(&harness_path)
        .status()
        .expect("run rustc");
    assert!(status.success(), "failed to compile drop harness");

    let started = Instant::now();
    let mut seed = start_seed;
    let mut done = 0usize;

    loop {
        if let Some(secs) = max_seconds {
            if started.elapsed() >= Duration::from_secs(secs) {
                break;
            }
        } else if done >= count {
            break;
        }

        // 1. Normal + early break exact-once drop verification.
        let out = Command::new(&bin).args(["normal", &seed.to_string()]).output().unwrap();
        assert!(
            out.status.success(),
            "normal drop test failed on seed {seed}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let line = String::from_utf8_lossy(&out.stdout);
        assert!(line.contains("TRACKER_OK:") && !line.contains("TRACKER_BAD:"), "drop mismatch on seed {seed}: {line}");

        // 2. Panic inside sort_with / retain / Map.retain / map (must unwind cleanly without abort/double-free).
        let case_id = (seed % 4) as u32;
        let n = *BOUNDARY_SIZES.get((seed as usize) % BOUNDARY_SIZES.len()).unwrap_or(&8);
        let n = n.max(5);
        let out = Command::new(&bin)
            .args(["panic", &seed.to_string(), &case_id.to_string(), &n.to_string()])
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(
            out.status.success() && stdout.contains("TRACKER_OK:") && !stdout.contains("TRACKER_BAD:"),
            "unwind panic drop check failed on seed {seed} case {case_id} n {n}:\nstdout: {stdout}\nstderr: {}",
            String::from_utf8_lossy(&out.stderr)
        );

        seed += 1;
        done += 1;
    }

    let _ = std::fs::remove_dir_all(&work);
    eprintln!("fuzz_drop_and_unwind ran {done} rounds in {:.1}s, 0 finding(s)", started.elapsed().as_secs_f64());
}

// ===========================================================================
// 3. `Json` vs `serde_json` + Numbers from/to text bit-for-bit vs Rust
// ===========================================================================

const JSON_PKG_TOML: &str = r#"[package]
name = "json_fuzz"

[rust]
serde_json = "1"
"#;

const JSON_DRIVER_NZ: &str = r##"use Rust.serde_json.{Value, from_str, to_string}

let canon_nz (v: &Json.Value) : String =
  match v with
    | .Null -> "null"
    | .Bool b -> "bool:#{b}"
    | .Number n -> "num:#{n}"
    | .Text s -> "str:#{s}"
    | .List xs ->
      let mut parts: Vector<String> = []
      for x in xs
        parts.push (canon_nz x)
      "[#{parts.join ","}]"
    | .Object fields ->
      let mut keys: Vector<String> = []
      for (k, _) in fields
        keys.push k.clone
      keys.sort
      let mut parts: Vector<String> = []
      for k in keys
        parts.push "#{k}=#{canon_nz (fields.get k).unwrap}"
      "{#{parts.join ","}}"

let vals_match (a: &Json.Value) (b: &Json.Value) : bool =
  match (a, b) with
    | (.Null, .Null) -> true
    | (.Bool x, .Bool y) -> x == y
    | (.Text x, .Text y) -> x == y
    | (.Number x, .Number y) ->
      if x.ieee_eq y then
        true
      else
        // serde_json's float parser can differ by 1 ULP from Rust's exact f64::from_str
        // for exponents past 10^22; allow 1 ULP between Json.parse and serde_json here.
        (x - y).abs <= x.abs * 1e-15
    | (.List xs, .List ys) ->
      return false if xs.len != ys.len
      for i in 0..xs.len
        return false if !(vals_match xs[i] ys[i])
      true
    | (.Object fx, .Object fy) ->
      return false if fx.len != fy.len
      for (k, vx) in fx
        let Some vy = fy.get k else return false
        return false if !(vals_match vx vy)
      true
    | _ -> false

let main (path: String) =
  let content = try Fs.read path
  for line in content.lines
    let raw = if line == "__EMPTY__" then "" else line.replace "\\N" "\n" |> .replace "\\R" "\r"
    let nz_res = Json.parse raw
    let sj_res: Result<Value, _> = from_str raw
    match (nz_res, sj_res) with
      | (Ok nv, Ok sv) ->
        let back = to_string &sv |> .unwrap
        let nz_back = Json.parse back
        match nz_back with
          | Ok nv2 ->
            // For standalone numbers, also verify Json.parse matches Rust's exact f64.parse bit-for-bit.
            let exact_ok =
              match nv with
                | .Number n ->
                  match raw.trim.parse with
                    | Ok exact -> n.total_cmp exact == 0
                    | Err _ -> true
                | _ -> true
            if exact_ok && vals_match nv nv2 then
              print "ok"
            else
              print "DIFF_VAL: raw=#{raw} back=#{back} nz=#{canon_nz nv} vs sj=#{canon_nz nv2}"
          | Err e -> print "DIFF_REPARSE: #{e}"
      | (Err _, Err _) -> print "ok"
      | (Ok nv, Err _) -> print "NZ_OK_SJ_ERR: #{canon_nz nv}"
      | (Err e, Ok _) -> print "NZ_ERR_SJ_OK: #{e}"
"##;

const NUMBERS_DRIVER_NZ: &str = r##"let main (path: String) =
  let content = try Fs.read path
  for line in content.lines
    continue if line.is_empty
    let p = line.split "\t"
    let op = p[0]
    if op == "i64" then
      let r: Result<i64, String> = p[1].parse
      match r with
        | Ok v -> print "ok:#{v}:#{v:x}"
        | Err _ -> print "err"
    else if op == "u64" then
      let r: Result<u64, String> = p[1].parse
      match r with
        | Ok v -> print "ok:#{v}:#{v:x}"
        | Err _ -> print "err"
    else if op == "i8" then
      let r: Result<i8, String> = p[1].parse
      match r with
        | Ok v -> print "ok:#{v}"
        | Err _ -> print "err"
    else if op == "base" then
      let b: u32 = p[1].parse.unwrap
      let r: Result<i64, String> = p[2].parse_base b
      match r with
        | Ok v -> print "ok:#{v}"
        | Err _ -> print "err"
    else if op == "f64" then
      let r: Result<f64, String> = p[1].parse
      match r with
        | Ok v ->
          let s = "#{v}"
          let r2: Result<f64, String> = s.parse
          match r2 with
            | Ok v2 -> print "ok:#{s}|#{v.total_cmp v2}"
            | Err _ -> print "roundtrip_err:#{s}"
        | Err _ -> print "err"
    else if op == "f32" then
      let r: Result<f32, String> = p[1].parse
      match r with
        | Ok v -> print "ok:#{v}"
        | Err _ -> print "err"
"##;

fn gen_json_cases(seed: u64) -> Vec<String> {
    let mut rng = Rng::from_seed(seed);
    let mut cases = Vec::new();
    let fixed = [
        "null",
        "true",
        "false",
        "0",
        "-0",
        "42",
        "-123456",
        "3.14159",
        "1e-10",
        "1E+20",
        "\"\"",
        "\"hello\\nworld\\t\\r\\\\\\\"\\/\\b\\f\"",
        "\"\\u0041\\u00e9\\u65e5\\u672c\"",
        "\"\\uD83D\\uDE85\"",
        "\"\\uD800\"",
        "\"\\uDC00\"",
        "\"\\uD83D\\u0041\"",
        "01",
        "-01",
        ".5",
        "1.",
        "+1",
        "[1, 2,]",
        "{\"a\": 1,}",
        "{a: 1}",
        "{\"a\":1,\"b\":[true,false,null,\"é\"]}",
        "[[[[[[[[[[1]]]]]]]]]]",
        "1e309",
        "-1e309",
        "\"unterminated",
        "tru",
        "1 2",
        "__EMPTY__",
    ];
    for f in fixed {
        cases.push(f.to_string());
    }
    // Random JSON values & mutations
    for _ in 0..40 {
        let s = match rng.below(8) {
            0 => format!("{}", (rng.next_u64() as i64) % 100_000),
            1 => format!("{}.{}e{}", (rng.below(100) as i32) - 50, rng.below(1000), (rng.below(40) as i32) - 20),
            2 => {
                let esc = *rng.pick(&[
                    "\\n",
                    "\\t",
                    "\\\"",
                    "\\\\",
                    "\\/",
                    "\\b",
                    "\\f",
                    "\\u0041",
                    "\\uD83D\\uDE85",
                    "é",
                    "日",
                ]);
                format!("\"a{esc}b\"")
            }
            3 => {
                let d = 1 + rng.below(25);
                format!("{}1{}", "[".repeat(d), "]".repeat(d))
            }
            4 => format!(
                "{{\"k{}\":{},\"k{}\":\"{}\"}}",
                rng.below(5),
                rng.below(99),
                rng.below(5),
                rng.pick(&["x", "é", "日本"])
            ),
            5 => {
                // Random broken JSON
                let bad =
                    *rng.pick(&["[1,,2]", "{\"a\"}", "00", "\"\\x41\"", "\"\\u123\"", "NaN", "Infinity", "undefined"]);
                bad.to_string()
            }
            6 => format!("  [ {}, {}, {} ]  ", rng.below(10), rng.pick(&["true", "false", "null"]), rng.below(10)),
            _ => format!("{{\"a\":{{\"b\":[{},\"{}\"]}}}}", (rng.below(20) as i32) - 10, rng.pick(&["ok", "café"])),
        };
        cases.push(s);
    }
    cases
}

fn gen_number_cases(seed: u64) -> Vec<(String, String)> {
    let mut rng = Rng::from_seed(seed);
    let mut cases = Vec::new();

    for s in [
        "0",
        "-0",
        "1",
        "-1",
        "127",
        "-128",
        "128",
        "-129",
        "9223372036854775807",
        "-9223372036854775808",
        "9223372036854775808",
        "abc",
        "+5",
        " 1 ",
    ] {
        let trimmed = s.trim();
        let exp_i64 = match trimmed.parse::<i64>() {
            Ok(v) => format!("ok:{v}:{v:x}"),
            Err(_) => "err".into(),
        };
        cases.push((format!("i64\t{s}"), exp_i64));
        let exp_u64 = match trimmed.parse::<u64>() {
            Ok(v) => format!("ok:{v}:{v:x}"),
            Err(_) => "err".into(),
        };
        cases.push((format!("u64\t{s}"), exp_u64));
        let exp_i8 = match trimmed.parse::<i8>() {
            Ok(v) => format!("ok:{v}"),
            Err(_) => "err".into(),
        };
        cases.push((format!("i8\t{s}"), exp_i8));
    }

    // parse_base 2..=36
    for _ in 0..20 {
        let base = 2 + (rng.below(35) as u32);
        let s = *rng.pick(&["0", "10", "-10", "ff", "ZZ", "7fffffff", "-80000000", "10101", "xyz"]);
        let exp = match i64::from_str_radix(s.trim(), base) {
            Ok(v) => format!("ok:{v}"),
            Err(_) => "err".into(),
        };
        cases.push((format!("base\t{base}\t{s}"), exp));
    }

    // f64 & f32 edge cases + random bit patterns
    let mut f64_vals =
        vec![0.0f64, -0.0, 1.0, -1.0, f64::MIN_POSITIVE, f64::MAX, f64::MIN, 5e-324, 0.1 + 0.2, 1e20, 1e-20];
    for _ in 0..25 {
        let bits = rng.next_u64();
        let v = f64::from_bits(bits);
        if v.is_finite() {
            f64_vals.push(v);
        }
    }
    for v in f64_vals {
        let s = format!("{v:?}");
        let exp = match s.parse::<f64>() {
            Ok(v2) => format!("bits:{}", v2.to_bits()),
            Err(_) => "err".into(),
        };
        cases.push((format!("f64\t{s}"), exp));
    }
    for s in ["0.0", "-0.0", "1.5", "-3.25", "1e-38", "3.4028235e38", "not_a_float"] {
        let exp = match s.parse::<f32>() {
            Ok(v) => format!("bits:{}", v.to_bits()),
            Err(_) => "err".into(),
        };
        cases.push((format!("f32\t{s}"), exp));
    }

    cases
}

#[test]
fn fuzz_json_and_numbers() {
    let start_seed = setting("NOZOMI_FUZZ_SEED").unwrap_or(DEFAULT_SEED);
    let max_seconds = setting("NOZOMI_FUZZ_SECONDS");
    let count = setting("NOZOMI_FUZZ_BATCHES").map_or(10, |n| n as usize);
    let keep_going = std::env::var("NOZOMI_FUZZ_CONTINUE").is_ok();

    let work = for_test(&format!("fuzz-lib-json-{start_seed}-{}", std::process::id()));

    // 1. Build numbers driver (no crates needed).
    let num_bin = work.join("numbers_driver");
    build("numbers_driver.nz", NUMBERS_DRIVER_NZ, &work, &num_bin, false)
        .unwrap_or_else(|e| panic!("numbers driver build failed:\n{}", show_build_err(e)));

    // 2. Build JSON driver in a standalone package with `[rust] serde_json = "1"`.
    let pkg_dir = work.join("json_pkg");
    std::fs::create_dir_all(&pkg_dir).unwrap();
    std::fs::write(pkg_dir.join("package.toml"), JSON_PKG_TOML).unwrap();
    let json_nz = pkg_dir.join("main.nz");
    std::fs::write(&json_nz, JSON_DRIVER_NZ).unwrap();
    let json_bin = work.join("json_driver");
    let json_built = build(&json_nz.to_string_lossy(), JSON_DRIVER_NZ, &work.join("json_work"), &json_bin, false);
    if let Err(e) = &json_built {
        panic!(
            "json driver build failed:\n{}",
            show_build_err(BuildError::Tool(format!("{:?}", e.to_string_for_test())))
        );
    }

    let started = Instant::now();
    let mut seed = start_seed;
    let mut done = 0usize;
    let mut findings = Vec::new();

    loop {
        if let Some(secs) = max_seconds {
            if started.elapsed() >= Duration::from_secs(secs) {
                break;
            }
        } else if done >= count {
            break;
        }

        // Numbers check
        let num_cases = gen_number_cases(seed);
        let num_in = work.join("nums.txt");
        let num_lines: Vec<String> = num_cases.iter().map(|(l, _)| l.clone()).collect();
        std::fs::write(&num_in, num_lines.join("\n") + "\n").unwrap();
        let out = Command::new(&num_bin).arg(&num_in).output().unwrap();
        assert!(out.status.success(), "numbers driver crashed: {}", String::from_utf8_lossy(&out.stderr));
        let got_lines: Vec<&str> = std::str::from_utf8(&out.stdout).unwrap().lines().collect();
        for (i, ((input, exp), got)) in num_cases.iter().zip(got_lines.iter()).enumerate() {
            let ok = if input.starts_with("f64\t") {
                match (exp.strip_prefix("bits:"), got.strip_prefix("ok:")) {
                    (Some(exp_bits), Some(rest)) => {
                        let (s, cmp) = rest.split_once('|').unwrap_or(("", ""));
                        cmp == "0"
                            && s.parse::<f64>().ok().map(|v| v.to_bits().to_string()).as_deref() == Some(exp_bits)
                    }
                    (None, None) => got == exp,
                    _ => false,
                }
            } else if input.starts_with("f32\t") {
                match (exp.strip_prefix("bits:"), got.strip_prefix("ok:")) {
                    (Some(exp_bits), Some(s)) => {
                        s.parse::<f32>().ok().map(|v| v.to_bits().to_string()).as_deref() == Some(exp_bits)
                    }
                    (None, None) => got == exp,
                    _ => false,
                }
            } else {
                got == exp
            };
            if !ok {
                let msg = format!(
                    "=== NUMBER FIND seed {seed} #{i} ===\ninput: {input:?}\n  nozomi: {got:?}\n  rust:   {exp:?}"
                );
                eprintln!("{msg}");
                findings.push(msg);
                if !keep_going {
                    break;
                }
            }
        }

        // JSON check
        let jcases = gen_json_cases(seed);
        let j_in = work.join("json.txt");
        std::fs::write(&j_in, jcases.join("\n") + "\n").unwrap();
        let jout = Command::new(&json_bin).arg(&j_in).output().unwrap();
        assert!(jout.status.success(), "json driver crashed: {}", String::from_utf8_lossy(&jout.stderr));
        for (i, (raw, line)) in jcases.iter().zip(std::str::from_utf8(&jout.stdout).unwrap().lines()).enumerate() {
            if line != "ok" {
                let msg = format!("=== JSON FIND seed {seed} #{i} ===\ninput: {raw:?}\n  result: {line}");
                eprintln!("{msg}");
                findings.push(msg);
                if !keep_going {
                    break;
                }
            }
        }

        if !findings.is_empty() && !keep_going {
            break;
        }
        seed += 1;
        done += 1;
    }

    let _ = std::fs::remove_dir_all(&work);
    eprintln!(
        "fuzz_json_and_numbers ran {done} batches in {:.1}s, {} finding(s)",
        started.elapsed().as_secs_f64(),
        findings.len()
    );
    assert!(findings.is_empty(), "found {} bug(s):\n\n{}", findings.len(), findings.join("\n\n"));
}

trait BuildErrExt {
    fn to_string_for_test(&self) -> String;
}

impl BuildErrExt for BuildError {
    fn to_string_for_test(&self) -> String {
        match self {
            BuildError::Tool(m) | BuildError::Elsewhere(m) => m.clone(),
            BuildError::Program(errs, sources) => errs
                .iter()
                .map(|e| format!("{}: error[{}]: {}", sources.place(&e.span), e.code, e.message))
                .collect::<Vec<_>>()
                .join("\n"),
        }
    }
}

// ===========================================================================
// 4. Short sequences under Miri (`--check-unsafe`) and `nozomi run`
// ===========================================================================

const MIRI_PROGRAM: &str = r##"use Nozomi.SortedMap
use Nozomi.Deque
use Nozomi.Heap
use Nozomi.Pool
use Nozomi.Texts

struct Loud
  id: usize
  text: String
  dropped: &Mutex<Vector<u32>>

impl Drop for Loud
  let drop &mut self =
    let mut g = self.dropped.lock
    g.value[self.id] += 1

let main () =
  let dropped: Mutex<Vector<u32>> = Mutex.new []
  let make = fun (tag: String) ->
    let mut g = dropped.lock
    let id = g.value.len
    g.value.push 0
    Loud { id, text: "#{tag}-#{id}", dropped: &dropped }

  // Vector growth across 0, 1, 4, 8, 9 + insert/remove/swap_remove/retain/split_off/break-move
  let mut xs: Vector<Loud> = []
  for _ in 0..10
    xs.push (make "v")
  _ = xs.remove 2
  _ = xs.swap_remove 0
  xs.insert 1 (make "ins")
  xs.retain (fun x -> x.id % 2 == 0)
  let tail = xs.split_off 1
  for item in move tail
    break if item.id > 0
  xs.clear

  // Map + Set + SortedMap + Deque + Heap + Pool + Texts + String
  let mut mp: Map<String, Loud> = Map.new
  for i in 0usize..10
    mp.insert "k#{i}" (make "m")
  _ = mp.remove "k3"
  mp.retain (fun _ x -> x.id % 2 == 1)
  mp.clear

  let mut sm: SortedMap<i32, Loud> = SortedMap.new
  for i in 0i32..12
    sm.insert i (make "sm")
  _ = sm.pop_first
  _ = sm.pop_last
  _ = sm.remove 5
  drop sm

  let mut dq: Deque<Loud> = Deque.new
  for i in 0usize..9
    if i % 2 == 0 then dq.push_front (make "df") else dq.push_back (make "db")
  _ = dq.pop_front
  _ = dq.pop_back
  drop dq

  let mut pl: Pool<Loud> = Pool.new
  let a = pl.add (make "p")
  let _ = pl.add (make "p")
  _ = pl[a].text.len
  drop pl

  let mut ts = Texts.new
  ts.push "café"
  ts.push "日本語"
  print "#{ts.len}:#{ts[0]}:#{ts[1]}"

  let mut st = Set.from ["a", "b", "c"]
  _ = st.remove "b"
  print "#{st.len}"

  let mut hp: Heap<i32> = Heap.new
  for x in [3i32, 1, 4, 1, 5, 9]
    hp.push x
  print "#{hp.pop:?}"

  let mut g = dropped.lock
  let mut bad: usize = 0
  for c in g.value
    if c != 1 then bad += 1
  print "drops=#{g.value.len} bad=#{bad}"
"##;

const RUN_PARITY_PROGRAM: &str = r##"use Nozomi.SortedMap
use Nozomi.Deque
use Nozomi.Heap

let main () =
  let mut v: Vector<i32> = [5, 1, 4, 2, 3, 2]
  v.sort
  v.dedup
  v.insert 2 99
  _ = v.swap_remove 0
  print "#{v:?}"

  let mut m: Map<String, i32> = Map.new
  for i in 0i32..10
    m.insert "k#{i}" i
  _ = m.remove "k4"
  m.retain (fun _ val_i -> val_i % 2 == 0)
  print "#{m.to_vector:?}"

  let mut sm: SortedMap<i32, i32> = SortedMap.new
  for i in 0i32..35
    sm.insert ((i * 17) % 35) i
  _ = sm.remove 10
  print "#{sm.len}:#{sm.first:?}:#{sm.last:?}"

  let mut dq: Deque<i32> = Deque.new
  for i in 0i32..10
    if i % 2 == 0 then dq.push_front i else dq.push_back i
  print "#{dq.pop_front:?}:#{dq.pop_back:?}:#{dq.len}"

  let mut hp: Heap<i32> = Heap.new
  for x in [7i32, 2, 9, 1, 9, 4]
    hp.push x
  print "#{hp.pop:?}:#{hp.pop:?}"

  let s = "  café 日本語  "
  print "#{s.trim}|#{s.len}|#{s.chars.count}"
"##;

#[test]
fn fuzz_library_miri_and_run() {
    let work = for_test(&format!("fuzz-lib-miri-{}", std::process::id()));

    // 1. Run under Miri (`--check-unsafe`), confirming Miri runs and finds 0 UB.
    let miri_work = work.join("miri");
    std::fs::create_dir_all(&miri_work).unwrap();
    let code = match miri::run("miri_lib.nz", MIRI_PROGRAM, &[], &miri_work).map_err(show_build_err) {
        Ok(code) => code,
        Err(e) if e.contains("needs Miri") => {
            eprintln!("skipped: Miri isn't installed");
            0
        }
        Err(e) => panic!("Miri check failed:\n{e}"),
    };
    assert_eq!(code, 0, "Miri program exited with code {code}");

    // 2. Compare `nozomi run` (interpreter) vs `nozomi build` on collections + String.
    let ToRun { file, facts, .. } = check_to_run("parity.nz", RUN_PARITY_PROGRAM, false)
        .unwrap_or_else(|e| panic!("check_to_run failed:\n{}", show_build_err(e)));
    let (res, out) = run_checked(&file, vec![], Output::Capture(String::new()), facts);
    let Output::Capture(run_out) = out else { unreachable!() };
    res.unwrap_or_else(|e| panic!("interpreter failed: {}", e.msg));

    let bin = work.join("parity_bin");
    build("parity.nz", RUN_PARITY_PROGRAM, &work.join("parity_work"), &bin, false)
        .unwrap_or_else(|e| panic!("parity build failed:\n{}", show_build_err(e)));
    let exe = Command::new(&bin).output().unwrap();
    assert!(exe.status.success(), "parity binary failed: {}", String::from_utf8_lossy(&exe.stderr));
    let build_out = String::from_utf8_lossy(&exe.stdout);
    assert_eq!(build_out, run_out, "interpreter vs build mismatch on library parity test");

    let _ = std::fs::remove_dir_all(&work);
}
