//! Where a grid picker's tiles stand, and where the keys go from each: rows of `COLUMNS`, a new row at each section.

use crate::app::integrations::GridItem;
use crate::GridTile;

pub(crate) const COLUMNS: usize = 3;

/// Each tile's row and column.
fn places(items: &[GridItem]) -> Vec<(usize, usize)> {
    let (mut row, mut col) = (0, 0);
    let mut places = Vec::with_capacity(items.len());
    for (i, item) in items.iter().enumerate() {
        let starts = i > 0 && item.section != items[i - 1].section;
        if col == COLUMNS || (starts && col > 0) {
            (row, col) = (row + 1, 0);
        }
        places.push((row, col));
        col += 1;
    }
    places
}

pub(crate) fn tiles(items: &[GridItem]) -> Vec<GridTile> {
    let places = places(items);
    let at = |row: usize, col: usize| places.iter().position(|p| *p == (row, col));
    // The tile in `row` under or over `col`, or the row's last where it is shorter.
    let in_row = |row: usize, col: usize| (0..=col).rev().find_map(|c| at(row, c));
    let mut sections = 0;
    items
        .iter()
        .enumerate()
        .map(|(i, item)| {
            let (row, col) = places[i];
            let head = if !item.section.is_empty() && (i == 0 || item.section != items[i - 1].section) { item.section } else { "" };
            sections += usize::from(!head.is_empty());
            let or_here = |to: Option<usize>| to.unwrap_or(i) as i32;
            let (r, g, b) = item.colour.unwrap_or_default();
            GridTile {
                name: item.name.into(),
                mark: item.mark.into(),
                swatch: item.colour.is_some(),
                colour: slint::Color::from_rgb_u8(r, g, b),
                checked: item.checked,
                head: head.into(),
                section: sections as i32,
                row: row as i32,
                col: col as i32,
                up: or_here(row.checked_sub(1).and_then(|above| in_row(above, col))),
                down: or_here(in_row(row + 1, col)),
                left: or_here(col.checked_sub(1).and_then(|c| at(row, c))),
                right: or_here(at(row, col + 1)),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid(sections: &[(&'static str, usize)]) -> Vec<GridTile> {
        let items: Vec<GridItem> = sections.iter().flat_map(|(section, n)| (0..*n).map(|_| GridItem { section, ..Default::default() })).collect();
        tiles(&items)
    }

    #[test]
    fn a_section_starts_a_row_and_takes_a_caption() {
        let t = grid(&[("", 1), ("General", 4), ("Consoles", 2)]);
        let rows: Vec<(i32, i32)> = t.iter().map(|t| (t.row, t.col)).collect();
        assert_eq!(rows, [(0, 0), (1, 0), (1, 1), (1, 2), (2, 0), (3, 0), (3, 1)]);
        let heads: Vec<&str> = t.iter().map(|t| t.head.as_str()).collect();
        assert_eq!(heads, ["", "General", "", "", "", "Consoles", ""]);
        assert_eq!(t.iter().map(|t| t.section).collect::<Vec<_>>(), [0, 1, 1, 1, 1, 2, 2]);
    }

    #[test]
    fn keys_keep_the_column_where_they_can_and_stop_at_the_edges() {
        let t = grid(&[("", 1), ("General", 4), ("Consoles", 2)]);
        assert_eq!((t[0].up, t[0].left, t[0].right, t[0].down), (0, 0, 0, 1), "alone in its row");
        assert_eq!((t[3].up, t[3].down), (0, 4), "a shorter row gives its last tile");
        assert_eq!((t[2].left, t[2].right, t[3].right), (1, 3, 3));
        assert_eq!((t[4].down, t[6].up, t[6].down), (5, 4, 6));
    }
}
