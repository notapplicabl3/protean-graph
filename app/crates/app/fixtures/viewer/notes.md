# Review notes

The thinker read the **three bands** and wrote this note for the operator.

## What changed

- The drift is in the second band only.
- The first and third bands hold their place.
  - A nested point under the second item.

1. Read the band log.
2. Compare the tick before the change.

> The bands drift because the clock skips one tick at the seam.

```rust
fn drift(ticks: u32) -> f32 {
    ticks as f32 * 0.5
}
```

| Band | Drift | Status |
|---|---:|---|
| One | 0.0 | still |
| Two | 1.5 | moves |
| Three | 0.0 | still |

See [the band log](https://example.com/bands) for the full record.
