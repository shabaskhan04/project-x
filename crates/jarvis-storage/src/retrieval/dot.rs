pub(crate) fn scalar(a: &[i8], b: &[i8]) -> i32 {
    a.iter().zip(b).map(|(&x, &y)| x as i32 * y as i32).sum()
}
pub(crate) fn dot(a: &[i8], b: &[i8]) -> i32 {
    #[cfg(target_arch = "aarch64")]
    if std::arch::is_aarch64_feature_detected!("neon") {
        use std::arch::aarch64::*;
        let mut sum = 0;
        let mut n = 0;
        while n + 8 <= a.len().min(b.len()) {
            // Both loads stay inside the slices. Widen before adding products.
            unsafe {
                sum += vaddlvq_s16(vmull_s8(
                    vld1_s8(a.as_ptr().add(n)),
                    vld1_s8(b.as_ptr().add(n)),
                ));
            }
            n += 8;
        }
        return sum + scalar(&a[n..], &b[n..]);
    }
    scalar(a, b)
}

#[test]
fn parity() {
    for n in 1..=513 {
        let a: Vec<_> = (0..n).map(|i| i as i8).collect();
        let b: Vec<_> = (0..n).map(|i| (i * 79 + 5) as i8).collect();
        for v in [&a, &b] {
            assert_eq!(dot(&a, v), scalar(&a, v));
        }
    }
}
