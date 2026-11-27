//! Saddle-stitch booklet imposition.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SheetPair {
    /// 1-based source page, or 0 for a blank filler page.
    pub left_page: u32,
    pub right_page: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sheet {
    pub front: SheetPair,
    pub back: SheetPair,
}

/// Pair pages so that, after printing double-sided and folding in half, the
/// booklet reads in order.
pub fn generate_booklet_sheets(page_numbers: &[u32]) -> Vec<Sheet> {
    let count = page_numbers.len();
    if count == 0 {
        return Vec::new();
    }

    let remainder = count % 4;
    let padded = if remainder == 0 { count } else { count + (4 - remainder) };

    let mut pages = vec![0u32; padded];
    pages[..count].copy_from_slice(page_numbers);

    let mut sheets = Vec::with_capacity(padded / 4);
    for s in 0..(padded / 4) {
        let left_front = padded - 2 * s - 1;
        let right_front = 2 * s;
        let left_back = 2 * s + 1;
        let right_back = padded - 2 * s - 2;

        sheets.push(Sheet {
            front: SheetPair {
                left_page: pages[left_front],
                right_page: pages[right_front],
            },
            back: SheetPair {
                left_page: pages[left_back],
                right_page: pages[right_back],
            },
        });
    }

    sheets
}

/// Flatten the imposition into the physical page sequence that gets written out.
pub fn physical_pages(sheets: &[Sheet]) -> Vec<SheetPair> {
    let mut out = Vec::with_capacity(sheets.len() * 2);
    for sheet in sheets {
        out.push(sheet.front);
        out.push(sheet.back);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eight_pages_make_two_sheets() {
        let sheets = generate_booklet_sheets(&[1, 2, 3, 4, 5, 6, 7, 8]);
        assert_eq!(sheets.len(), 2);

        assert_eq!(sheets[0].front.left_page, 8);
        assert_eq!(sheets[0].front.right_page, 1);
        assert_eq!(sheets[0].back.left_page, 2);
        assert_eq!(sheets[0].back.right_page, 7);

        assert_eq!(sheets[1].front.left_page, 6);
        assert_eq!(sheets[1].front.right_page, 3);
        assert_eq!(sheets[1].back.left_page, 4);
        assert_eq!(sheets[1].back.right_page, 5);
    }

    #[test]
    fn five_pages_pad_to_two_sheets() {
        let sheets = generate_booklet_sheets(&[1, 2, 3, 4, 5]);
        assert_eq!(sheets.len(), 2, "padded to 8 pages");
        // Padded with blanks: [1,2,3,4,5,0,0,0]
        assert_eq!(sheets[0].front.left_page, 0);
        assert_eq!(sheets[0].front.right_page, 1);
        assert_eq!(sheets[0].back.left_page, 2);
        assert_eq!(sheets[0].back.right_page, 0);
        assert_eq!(sheets[1].front.left_page, 0);
        assert_eq!(sheets[1].front.right_page, 3);
        assert_eq!(sheets[1].back.left_page, 4);
        assert_eq!(sheets[1].back.right_page, 5);
    }

    #[test]
    fn four_pages_make_one_sheet() {
        let sheets = generate_booklet_sheets(&[1, 2, 3, 4]);
        assert_eq!(sheets.len(), 1);
        assert_eq!(sheets[0].front.left_page, 4);
        assert_eq!(sheets[0].front.right_page, 1);
        assert_eq!(sheets[0].back.left_page, 2);
        assert_eq!(sheets[0].back.right_page, 3);
    }

    #[test]
    fn empty_input_is_empty_output() {
        assert!(generate_booklet_sheets(&[]).is_empty());
    }

    #[test]
    fn every_page_appears_exactly_once() {
        for count in 1..=20usize {
            let pages: Vec<u32> = (1..=count as u32).collect();
            let sheets = generate_booklet_sheets(&pages);
            let mut seen: Vec<u32> = Vec::new();
            for pair in physical_pages(&sheets) {
                for page in [pair.left_page, pair.right_page] {
                    if page != 0 {
                        seen.push(page);
                    }
                }
            }
            seen.sort_unstable();
            assert_eq!(seen, pages, "count={count}");
        }
    }
}
