//! The list of files a file manager puts on the Windows clipboard
//! (`CF_HDROP`): a `DROPFILES` header, then names that each end in a zero,
//! then one more zero.

/// Size of `DROPFILES`.
const HEADER_SIZE: usize = 20;
/// Where the header says whether the names are UTF-16.
const WIDE_FLAG: usize = 16;

/// The names in a `DROPFILES` block. `None` when the block is not one or lists nothing.
pub fn parse(bytes: &[u8]) -> Option<Vec<String>> {
    if bytes.len() < HEADER_SIZE {
        return None;
    }
    let offset = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize;
    let is_wide = bytes[WIDE_FLAG] != 0;
    let list = bytes.get(offset..)?;
    let mut files = Vec::new();
    if is_wide {
        let words: Vec<u16> = list
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u16::from_le_bytes(*pair))
            .collect();
        for name in words.split(|word| *word == 0) {
            if name.is_empty() {
                break;
            }
            files.push(String::from_utf16_lossy(name));
        }
    } else {
        for name in list.split(|byte| *byte == 0) {
            if name.is_empty() {
                break;
            }
            files.push(String::from_utf8_lossy(name).into_owned());
        }
    }
    (!files.is_empty()).then_some(files)
}

/// A `DROPFILES` block with UTF-16 names, as a file manager writes it.
pub fn build(files: &[String]) -> Vec<u8> {
    let mut bytes = vec![0_u8; HEADER_SIZE];
    bytes[..4].copy_from_slice(&(HEADER_SIZE as u32).to_le_bytes());
    bytes[WIDE_FLAG] = 1;
    for file in files {
        // A zero inside a name would end the list early.
        for unit in file.encode_utf16().filter(|unit| *unit != 0) {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
        bytes.extend_from_slice(&[0, 0]);
    }
    bytes.extend_from_slice(&[0, 0]);
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_list_survives_the_round_trip() {
        let files = vec![
            String::from(r"C:\Фото\кот.png"),
            String::from(r"D:\a b\c.txt"),
        ];
        assert_eq!(parse(&build(&files)), Some(files));
    }

    #[test]
    fn names_of_one_byte_per_character_are_read_too() {
        let mut block = vec![0_u8; HEADER_SIZE];
        block[0] = HEADER_SIZE as u8;
        block.extend_from_slice(b"C:\\a.txt\0C:\\b.txt\0\0");
        assert_eq!(
            parse(&block),
            Some(vec![String::from(r"C:\a.txt"), String::from(r"C:\b.txt")])
        );
    }

    #[test]
    fn a_broken_file_list_is_not_read() {
        assert_eq!(parse(&[0; 8]), None);
        assert_eq!(parse(&build(&[])), None);
        // The header points past the end of the block.
        let mut block = build(&[String::from("x")]);
        block[0] = 0xFF;
        assert_eq!(parse(&block), None);
        // An odd number of bytes: the last one is dropped.
        let mut odd = build(&[String::from("x")]);
        odd.pop();
        assert_eq!(parse(&odd), Some(vec![String::from("x")]));
    }
}
