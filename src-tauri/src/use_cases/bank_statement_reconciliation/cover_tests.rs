use super::*;

#[test]
fn bas_091_the_cover_says_how_far_the_items_go() {
    let cover = |items: &[i64]| {
        let cover = LineCover::of(100_000, items);
        (cover.covered_amount, cover.gap_amount, cover.extent)
    };

    assert_eq!(cover(&[]), (0, 100_000, CoverExtent::Nothing));
    assert_eq!(cover(&[60_000]), (60_000, 40_000, CoverExtent::Short));
    assert_eq!(cover(&[60_000, 40_000]), (100_000, 0, CoverExtent::Exact));
    assert_eq!(cover(&[60_000, 40_010]), (100_010, 10, CoverExtent::Over));
}
