use crate::raster::Raster;

/// Positions are in pixels, with the origin at the bottom left.
#[derive(Clone, Copy, Debug)]
pub enum Move {
    /// Laser off, to the start of the next row.
    NextRow { x: u32, y: u32 },
    /// Along the row at one burn level; level 0 crosses a white gap.
    Line { x: u32, y: u32, level: u8 },
}

/// Visits every move, top row first. Rows alternate direction, starting right to left;
/// blank rows are skipped.
///
/// The line ends are those of the Python version, so existing machine settings give the same
/// result: the outermost pixel only marks where the laser starts (a row with a single dark
/// pixel stays blank), and leftward lines reach one pixel past a change of level.
pub fn trace<E>(raster: &Raster, mut visit: impl FnMut(Move) -> Result<(), E>) -> Result<(), E> {
    let mut leftward = true;
    for (row, y) in raster.rows().zip((1..=raster.height()).rev()) {
        let Some(first) = row.iter().position(|&level| level != 0) else {
            continue;
        };
        let last = row.iter().rposition(|&level| level != 0).unwrap_or(first);

        let start = if leftward { last + 1 } else { first + 1 };
        visit(Move::NextRow { x: start as u32, y })?;

        let mut line = |x: usize, level: u8| {
            let x = x as u32;
            visit(Move::Line { x, y, level })
        };
        if first == last {
            line(if leftward { first } else { first + 2 }, 0)?;
        } else if leftward {
            for i in (first + 1..last).rev() {
                if row[i] != row[i - 1] {
                    line(i - 1, row[i])?;
                }
            }
            line(first + 1, row[first])?;
        } else {
            for i in first + 1..last {
                if row[i] != row[i + 1] {
                    line(i + 1, row[i])?;
                }
            }
            line(last + 1, row[last])?;
        }
        leftward = !leftward;
    }
    Ok(())
}
