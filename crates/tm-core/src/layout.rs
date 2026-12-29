//! 版面上與畫面框架無關的計算。

/// `count` 格排成幾欄：選能排滿、最接近方形的（32 → 8×4、24 → 6×4）。
/// 排不滿（質數，或只剩很扁的排法）就用開根號進位，最後一列留空。
pub fn grid_columns(count: usize) -> usize {
    let square = ((count as f64).sqrt().ceil() as usize).max(1);
    (square..=count)
        .find(|columns| count.is_multiple_of(*columns))
        // 欄數超過列數四倍就太扁了。
        .filter(|columns| *columns <= 4 * (count / columns))
        .unwrap_or(square)
}

#[cfg(test)]
mod tests {
    use super::grid_columns;

    #[test]
    fn fills_the_rectangle_when_it_can() {
        for (count, columns) in [
            (0, 1),
            (1, 1),
            (2, 2),
            (4, 2),
            (7, 3),
            (8, 4),
            (12, 4),
            (13, 4),
            (16, 4),
            (24, 6),
            (26, 6),
            (32, 8),
            (64, 8),
            (384, 24),
        ] {
            assert_eq!(grid_columns(count), columns, "{count}");
        }
    }
}
