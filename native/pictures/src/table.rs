//! Reader for the two column types needed from the game's data tables (.datc64).
use crate::source::utf16;
use crate::{u32_at, Result};

pub struct GameTable {
    data: Vec<u8>,
    rows: usize,
    row_length: usize,
    /// Start of the text section; text offsets count from here.
    texts: usize,
}

impl GameTable {
    pub fn new(data: Vec<u8>) -> Result<GameTable> {
        let rows = u32_at(&data, 0).unwrap_or(0) as usize;
        // The rows end where the marker stands at a multiple of the row count (the bytes can also occur inside a row).
        let texts = (4..data.len()).step_by(rows.max(1)).find(|&at| data[at..].starts_with(&[0xbb; 8]));
        let texts = texts.filter(|_| rows > 0).ok_or("unknown table format")?;
        Ok(GameTable { rows, row_length: (texts - 4) / rows, data, texts })
    }

    fn column<T>(&self, offset: usize, read: impl Fn(u32) -> T) -> Result<Vec<T>> {
        if offset + 8 > self.row_length {
            return Err("unknown table layout".into());
        }
        Ok((0..self.rows).filter_map(|i| u32_at(&self.data, 4 + i * self.row_length + offset)).map(read).collect())
    }

    /// UTF-16 texts, ended by four zero bytes.
    pub fn text(&self, offset: usize) -> Result<Vec<String>> {
        self.column(offset, |at| {
            let text = self.data.get(self.texts + at as usize..).unwrap_or(&[]);
            let end = (0..text.len()).step_by(2).find(|&i| u32_at(text, i).is_none_or(|end| end == 0));
            utf16(&text[..end.unwrap_or(0)])
        })
    }

    /// Row numbers in another table; None = no row.
    pub fn rows(&self, offset: usize) -> Result<Vec<Option<usize>>> {
        self.column(offset, |row| (row != 0xfefe_fefe).then_some(row as usize))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_texts_and_references() {
        let utf16 = |t: &str| t.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>();
        let texts = [&[0xbb; 8][..], &utf16("Heavy Belt"), &[0; 4], &utf16("Ring"), &[0; 4]].concat();
        let mut rows = vec![0; 4 + 2 * 24];
        rows[0] = 2;
        rows[4] = 8;
        rows[12] = 7;
        rows[28] = 8 + 20 + 4;
        rows[36..52].fill(0xfe);
        let t = GameTable::new([rows.clone(), texts].concat()).unwrap();
        assert_eq!(t.text(0).unwrap(), ["Heavy Belt", "Ring"]);
        assert_eq!(t.rows(8).unwrap(), [Some(7), None]);
        // A text position behind the end of the file: no text.
        assert_eq!(t.text(8).unwrap()[1], "");
        assert!(t.text(20).unwrap_err().contains("layout"));
        assert!(GameTable::new(rows).err().unwrap().contains("format"));
        assert!(GameTable::new(vec![0xbb; 20]).unwrap().text(0).is_err());
        assert!(GameTable::new([0; 4].into_iter().chain([0xbb; 8]).collect()).is_err());
        assert!(GameTable::new(Vec::new()).is_err());
    }
}
