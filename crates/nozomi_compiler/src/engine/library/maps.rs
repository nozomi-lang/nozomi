//! Maps. What `m[k] = v` and `m[k] += 1` do is here too, as `map_insert` and `map_entry`.

use super::super::map::{value_at, Map};
use super::super::run::{Machine, Out};
use super::super::steps::Do;
use super::super::value::Value;
use super::steps::fun;
use super::Gives;

/// A key and its hash, and where it is in the Map if it is there.
struct Found {
    map: Value,
    key: Value,
    hash: u32,
    place: Option<u32>,
}

/// Looks for the second argument in the first one.
fn find(m: &mut Machine, of: &Do) -> Result<Found, Out> {
    let (map, key) = (of.given[0].value(m)?, of.given[1].value(m)?);
    look_for(m, of, map, key)
}
fn look_for(m: &mut Machine, of: &Do, map: Value, key: Value) -> Result<Found, Out> {
    let hash = m.hash_of(&key, of.form);
    let place = m.place_in(&map, &key, hash, of.form);
    m.was_room(of.at)?;
    Ok(Found { map, key, hash, place })
}

pub fn map_new(_: &mut Machine, _: &Do) -> Gives {
    Ok(Value::Map(Box::default()))
}
fn count(m: &mut Machine, of: &Do) -> Result<usize, Out> {
    let map = of.given[0].value(m)?;
    Ok(m.behind(&map, |map| map.map().len()))
}
pub fn map_len(m: &mut Machine, of: &Do) -> Gives {
    count(m, of).map(Value::size)
}
pub fn map_is_empty(m: &mut Machine, of: &Do) -> Gives {
    Ok(Value::Bool(count(m, of)? == 0))
}

pub fn map_contains_key(m: &mut Machine, of: &Do) -> Gives {
    Ok(Value::Bool(find(m, of)?.place.is_some()))
}
pub fn map_get(m: &mut Machine, of: &Do) -> Gives {
    let found = find(m, of)?;
    let value = found.place.map(value_at).and_then(|i| match of.is_copied {
        true => m.item(&found.map, i),
        false => m.lent_item(&found.map, i),
    });
    Ok(Value::option(value, of.is_bare))
}

/// Gives the value that the key had before.
pub fn map_insert(m: &mut Machine, of: &Do) -> Gives {
    let (map, key, value) = (of.given[0].value(m)?, of.given[1].value(m)?, of.given[2].value(m)?);
    let found = look_for(m, of, map, key)?;
    let old = m.change_behind(&found.map, |map| {
        let map = map.map_mut();

        match found.place {
            Some(place) => Some(std::mem::replace(map.value_mut(place), value)),
            None => {
                map.add(found.hash, found.key, value);
                None
            }
        }
    });
    Ok(Value::option(old, of.is_bare))
}
pub fn map_remove(m: &mut Machine, of: &Do) -> Gives {
    let found = find(m, of)?;
    let value = found.place.map(|place| m.change_behind(&found.map, |map| map.map_mut().remove(place)));
    Ok(Value::option(value, of.is_bare))
}

/// A borrow of the value, which starts as the third argument if the key is new.
pub fn map_entry(m: &mut Machine, of: &Do) -> Gives {
    let (map, key, start) = (of.given[0].value(m)?, of.given[1].value(m)?, of.given[2].value(m)?);
    let found = look_for(m, of, map, key)?;

    let place = match found.place {
        Some(place) => place,
        None => {
            // A borrow of a small key is that itself.
            let (key, hash) = match m.code.is_small[of.form as usize] {
                true => (found.key, found.hash),
                false => m.clone_of_key(&found.key, found.hash, of.form, of.at)?,
            };
            m.change_behind(&found.map, |map| map.map_mut().add(hash, key, start))
        }
    };
    Ok(m.lent_item(&found.map, value_at(place)).unwrap_or_default())
}
/// Gives the value to a function, or `None` if the key is new, and puts there what it makes of it.
pub fn map_change(m: &mut Machine, of: &Do) -> Gives {
    let found = find(m, of)?;
    let change = fun(m, of, 2)?;
    let old = found.place.map(|place| {
        let take = |map: &mut Value| std::mem::take(map.map_mut().value_mut(place));
        m.change_behind(&found.map, take)
    });
    let new = change.call(m, [Value::option(old, of.is_bare)])?;
    m.change_behind(&found.map, |map| {
        let map: &mut Map = map.map_mut();

        match found.place {
            Some(place) => *map.value_mut(place) = new,
            None => _ = map.add(found.hash, found.key, new),
        }
    });
    Ok(Value::Empty)
}
