A float keeps about 16 digits, so a calculation with it is often a tiny bit
off: `0.1 + 0.2` is `0.30000000000000004`.

```nozomi
let is_done (total: f64) = total == 0.3
```

Allow a small difference:

```nozomi
let is_done (total: f64) = (total - 0.3).abs < 0.001
```

If it has to be exactly the same number, `total.ieee_eq 0.3` says so. It means
the same as `==`: a NaN is equal to nothing, and `-0.0` is equal to `0.0`.
