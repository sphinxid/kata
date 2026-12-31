//! Lines of Chinese, Japanese and Korean text.

use kata_layout::{FontDatabase, LaidOutParagraph, ParagraphLayouter};
use kata_model::typography::setting;
use kata_model::{Alignment, Document, Run, RunProps};
use kata_primitives::{HalfPt, Twip};

/// The fonts for tests show such characters as empty boxes of this width.
const EM: i32 = 300;

/// Lays text out in lines with room for `ems` characters.
fn lines(text: &str, ems: i32, settings: &[(&str, &str)], justify: bool) -> LaidOutParagraph {
    let mut doc = Document::new_empty();
    let id = doc.first_paragraph_id();
    let para = doc.paragraphs.get_mut(&id).expect("text");
    para.runs = vec![Run::text(
        text,
        RunProps {
            size: Some(HalfPt(40)),
            ..RunProps::default()
        },
    )];
    for (name, value) in settings {
        let name = format!("w:{name}");
        let value = setting(&name, value);
        para.props.extras.insert(name, value);
    }
    para.props.alignment = Some(if justify {
        Alignment::Justify
    } else {
        Alignment::Left
    });
    let para = para.clone();
    let width = Twip(EM * ems + 10);
    let fonts = FontDatabase::deterministic();
    ParagraphLayouter::layout_paragraph(&doc, &para, &fonts, width, Twip(720))
}

fn texts(paragraph: &LaidOutParagraph) -> Vec<String> {
    paragraph.lines.iter().map(|l| l.plain_text()).collect()
}

#[test]
fn some_characters_do_not_start_or_end_a_line() {
    // Punctuation in the margin
    let hangs = lines("漢字漢字。漢字", 4, &[], false);
    assert_eq!(texts(&hangs), ["漢字漢字。", "漢字"]);
    // Not in the margin: a character goes down with it.
    let off = [("overflowPunct", "0")];
    assert_eq!(texts(&lines("漢字漢字。漢字", 4, &off, false))[0], "漢字漢");
    // An opening bracket goes down too, and a small letter comes with one before it.
    assert_eq!(texts(&lines("漢字漢「字」", 4, &[], false))[0], "漢字漢");
    assert_eq!(texts(&lines("カタカナャユ", 4, &[], false))[0], "カタカ");
    // Without the rules
    let off = [("kinsoku", "0"), ("overflowPunct", "0")];
    assert_eq!(
        texts(&lines("漢字漢字。漢字", 4, &off, false))[0],
        "漢字漢字"
    );
}

#[test]
fn words_are_whole_or_not() {
    let text = "漢字 international";
    assert_eq!(texts(&lines(text, 6, &[], false))[0], "漢字 ");
    let broken = texts(&lines(text, 6, &[("wordWrap", "0")], false));
    assert!(broken[0].len() > "漢字 ".len(), "{broken:?}");
    assert_eq!(broken.concat(), text);
    let korean = "한국어 문서입니다";
    assert_eq!(texts(&lines(korean, 6, &[], false))[0], "한국어 ");
    let broken = texts(&lines(korean, 6, &[("wordWrap", "0")], false));
    assert_eq!(broken[0], "한국어 문서");
}

#[test]
fn there_is_some_room_between_ideographs_and_letters() {
    let wide = |settings: &[(&str, &str)]| {
        let laid_out = lines("漢a漢7漢", 20, settings, false);
        laid_out.lines[0].content_width.0
    };
    let all = wide(&[]);
    let quarter = 400 / 4;
    assert_eq!(all - wide(&[("autoSpaceDE", "0")]), 2 * quarter);
    assert_eq!(all - wide(&[("autoSpaceDN", "0")]), 2 * quarter);
    // Not at the end of a line
    let end = lines("漢字漢字ab", 4, &[], false);
    assert_eq!(texts(&end)[0], "漢字漢字");
    assert_eq!(end.lines[0].content_width, Twip(4 * EM));
}

#[test]
fn justified_lines_are_filled_between_the_characters() {
    let paragraph = lines("漢字漢字漢字漢字漢字", 4, &[], true);
    let line = &paragraph.lines[0];
    let last = line.spans.last().expect("text");
    assert!(
        (last.x + last.width - line.right_edge).0.abs() <= 10,
        "{line:?}"
    );
    // What hangs in the margin does not count.
    let paragraph = lines("漢字漢字。漢字", 4, &[], true);
    let line = &paragraph.lines[0];
    assert_eq!(line.right_edge, Twip(4 * EM + 10));
    let last = line.spans.last().expect("text");
    assert_eq!(last.x + last.width, line.right_edge + Twip(EM));
}

#[test]
fn brackets_can_be_narrow_at_the_start_of_a_line() {
    let line = |settings: &[(&str, &str)]| lines("「漢字」", 8, settings, false).lines[0].clone();
    let (usual, narrow) = (line(&[]), line(&[("topLinePunct", "1")]));
    assert_eq!(usual.content_width - narrow.content_width, Twip(EM / 2));
    assert_eq!(narrow.spans[0].glyphs[0].x_offset, Twip(-EM / 2));
}

#[test]
fn small_letters_can_stand_at_the_top_or_the_bottom_of_a_line() {
    let place = |value: &str| {
        let mut doc = Document::new_empty();
        let id = doc.first_paragraph_id();
        let para = doc.paragraphs.get_mut(&id).expect("text");
        let sized = |size| RunProps {
            size: Some(HalfPt(size)),
            ..RunProps::default()
        };
        para.runs = vec![Run::text("Big", sized(80)), Run::text("small", sized(20))];
        let name = "w:textAlignment".to_string();
        para.props
            .extras
            .insert(name.clone(), setting(&name, value));
        let para = para.clone();
        let fonts = FontDatabase::deterministic();
        let laid_out =
            ParagraphLayouter::layout_paragraph(&doc, &para, &fonts, Twip(9000), Twip(720));
        let line = laid_out.lines[0].clone();
        (
            line.height,
            line.spans
                .iter()
                .map(|s| s.glyphs[0].y_offset.0)
                .collect::<Vec<_>>(),
        )
    };
    let (height, usual) = place("auto");
    assert_eq!(usual, [0, 0]);
    let (top, middle, bottom) = (place("top"), place("center"), place("bottom"));
    assert!(
        top.1[1] < middle.1[1] && middle.1[1] < bottom.1[1],
        "{top:?} {bottom:?}"
    );
    assert!(top.1[1] < 0 && bottom.1[1] > 0);
    assert!([top.0, middle.0, bottom.0].iter().all(|h| *h == height));
}
