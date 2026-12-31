//! A picture in the format in which signatures carry what their line looks like (EMF).

/// A picture of red, green, blue and alpha as an enhanced metafile. `size` is in twips.
pub fn metafile(width: u32, height: u32, rgba: &[u8], size: (i32, i32)) -> Vec<u8> {
    let (w, h) = (width.max(1), height.max(1));
    let row = (w as usize * 3).next_multiple_of(4);
    let mut bits = Vec::with_capacity(row * h as usize);
    // From the last line to the first, blue before red, on white
    for line in rgba.chunks_exact(w as usize * 4).take(h as usize).rev() {
        let start = bits.len();
        for p in line.as_chunks::<4>().0 {
            let on_white = |c: u8| {
                let alpha = u32::from(p[3]);
                ((u32::from(c) * alpha + 255 * (255 - alpha)) / 255) as u8
            };
            bits.extend([on_white(p[2]), on_white(p[1]), on_white(p[0])]);
        }
        bits.resize(start + row, 0);
    }
    bits.resize(row * h as usize, 255);
    // Hundredths of a millimetre
    let frame = |twips: i32| (f64::from(twips) * 2540.0 / 1440.0).round() as i32;
    let picture = 80 + 40 + bits.len() as u32;
    let total = 108 + picture + 20;
    let mut out = Vec::with_capacity(total as usize);
    let mut put = |numbers: &[i32]| {
        for n in numbers {
            out.extend(n.to_le_bytes());
        }
    };
    let (w, h) = (w as i32, h as i32);
    put(&[
        1,
        108,
        0,
        0,
        w - 1,
        h - 1,
        0,
        0,
        frame(size.0),
        frame(size.1),
    ]);
    // " EMF", version, size, records, objects, description, palette
    put(&[0x464D_4520, 0x1_0000, total as i32, 3, 1, 0, 0, 0]);
    // A device whose pixels are those of the picture
    let millimetres = |twips: i32| (f64::from(twips) * 25.4 / 1440.0).round().max(1.0) as i32;
    put(&[w, h, millimetres(size.0), millimetres(size.1), 0, 0, 0]);
    put(&[millimetres(size.0) * 1000, millimetres(size.1) * 1000]);
    // Puts the picture into the frame
    put(&[81, picture as i32, 0, 0, w - 1, h - 1, 0, 0, 0, 0, w, h]);
    put(&[80, 40, 120, bits.len() as i32, 0, 0x00CC_0020, w, h]);
    put(&[40, w, h, 1 | 24 << 16, 0, bits.len() as i32, 0, 0, 0, 0]);
    out.extend(&bits);
    for n in [14_i32, 20, 0, 16, 20] {
        out.extend(n.to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_metafile_has_the_sizes_it_says() {
        let file = super::metafile(3, 2, &[200; 24], (1440, 720));
        let number = |at: usize| u32::from_le_bytes(file[at..at + 4].try_into().unwrap());
        assert_eq!(number(48) as usize, file.len());
        assert_eq!(&file[40..44], b" EMF");
        let mut at = 0;
        let mut kinds = Vec::new();
        while at < file.len() {
            kinds.push(number(at));
            at += number(at + 4) as usize;
        }
        assert_eq!((at, kinds), (file.len(), vec![1, 81, 14]));
    }
}
