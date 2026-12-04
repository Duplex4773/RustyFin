pub(crate) fn symmetric_bars(
    bytes: &[u8],
    width: usize,
    height: usize,
    stride: usize,
) -> Option<usize> {
    if width < 32
        || height < 64
        || width.checked_mul(4)? > stride
        || height.checked_mul(stride)? > bytes.len()
    {
        return None;
    }
    let dark = |y| {
        let offset = y * stride;
        let bright = (0..32).filter(|i| {
            let x = (2 * i + 1) * width / 64;
            bytes[offset + 4 * x..offset + 4 * x + 3]
                .iter()
                .any(|&v| v > 16)
        });
        bright.take(2).count() < 2
    };
    let limit = height / 4;
    let top = (0..=limit).find(|&row| !dark(row))?;
    let bottom = (0..=limit).find(|&row| !dark(height - 1 - row))?;
    // Require bands of similar thickness and picture detail inside both cut edges.
    let trim = top.min(bottom);
    if trim < (height / 50).max(2)
        || top.abs_diff(bottom) > (height / 50).max(2)
        || dark(top + 2)
        || dark(height - 3 - bottom)
    {
        return None;
    }
    Some(trim)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(top: usize, bottom: usize) -> Option<usize> {
        let (width, height, stride) = (160, 90, 656);
        let mut frame = vec![0; height * stride];
        for row in top..height - bottom {
            frame[row * stride..row * stride + width * 4].fill(150);
        }
        symmetric_bars(&frame, width, height, stride)
    }

    #[test]
    fn crop_preserves_all_columns_and_bounds_trim_to_the_thinner_bar() {
        assert_eq!(sample(9, 9), Some(9));
        assert_eq!(sample(8, 10), Some(8));
    }

    #[test]
    fn crop_ignores_clean_frames_asymmetric_edges_and_black_scenes() {
        assert_eq!(sample(0, 0), None);
        assert_eq!(sample(10, 0), None);
        assert_eq!(sample(7, 13), None);
        assert_eq!(sample(45, 45), None);
        assert_eq!(symmetric_bars(&[0; 128], 160, 90, 640), None);
    }
}
