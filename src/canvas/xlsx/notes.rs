//! Classic Excel notes: the text lives in comments XML, the hidden note boxes in VML.

use super::{NS, Table, Written, text, zipped};
use std::fmt::Write;

const LARGE: &str =
    "The cell notes are too large for this Excel copy. Shorten them or export without notes.";

pub(super) fn write(
    table: &Table,
    id: usize,
    remaining: &mut usize,
    parts: &mut Vec<(String, String)>,
    types: &mut String,
) -> Written<usize> {
    let mut notes: Vec<_> = table
        .sheet
        .cells()
        .iter()
        .filter_map(|(&at, cell)| Some((at, cell.note.as_deref()?)))
        .collect();
    if notes.is_empty() {
        return Ok(0);
    }
    notes.sort_unstable_by_key(|(at, _)| (at.row, at.col));
    let mut comments = format!(
        "<comments xmlns=\"{NS}\"><authors><author>Tables Canvas</author></authors><commentList>"
    );
    // Shape IDs are allocated in blocks of 1024, starting with block 1.
    let blocks = (1..=1 + notes.len() / 1024)
        .map(|n| n.to_string())
        .collect::<Vec<_>>()
        .join(",");
    let mut vml = format!(
        "<xml xmlns:v=\"urn:schemas-microsoft-com:vml\" xmlns:o=\"urn:schemas-microsoft-com:office:office\" xmlns:x=\"urn:schemas-microsoft-com:office:excel\">\
         <o:shapelayout v:ext=\"edit\"><o:idmap v:ext=\"edit\" data=\"{blocks}\"/></o:shapelayout>\
         <v:shapetype id=\"_x0000_t202\" coordsize=\"21600,21600\" o:spt=\"202\" path=\"m,l,21600r21600,l21600,xe\">\
         <v:stroke joinstyle=\"miter\"/><v:path gradientshapeok=\"t\" o:connecttype=\"rect\"/></v:shapetype>"
    );
    for (index, &(at, body)) in notes.iter().enumerate() {
        if at.col >= table.cols || at.row >= table.rows || table.holder(at) != at {
            return Err(
                "A note has no separate Excel cell. Unmerge its cell or export without notes.",
            );
        }
        let body = text(body).map_err(|_| {
            "A note is too long for Excel. Shorten it to 32,767 characters or export without notes."
        })?;
        append!(comments => "<comment ref=\"{at}\" authorId=\"0\"><text><t xml:space=\"preserve\">{body}</t></text></comment>");
        let (shape, row, col) = (1025 + index, at.row, at.col);
        let (left, right, top) = (col + 1, col + 3, row.saturating_sub(1));
        let bottom = top + 4;
        append!(vml => "<v:shape id=\"_x0000_s{shape}\" type=\"#_x0000_t202\" style=\"position:absolute;width:108pt;height:60pt;visibility:hidden\" fillcolor=\"#ffffe1\" o:insetmode=\"auto\">\
            <v:fill color2=\"#ffffe1\"/><v:shadow on=\"t\" obscured=\"t\"/><v:path o:connecttype=\"none\"/>\
            <v:textbox><div style=\"text-align:left\"/></v:textbox>\
            <x:ClientData ObjectType=\"Note\"><x:MoveWithCells/><x:SizeWithCells/>\
            <x:Anchor>{left}, 8, {top}, 2, {right}, 24, {bottom}, 2</x:Anchor>\
            <x:AutoFill>False</x:AutoFill><x:Row>{row}</x:Row><x:Column>{col}</x:Column></x:ClientData></v:shape>");
        if comments.len().max(vml.len()) > zipped::MAX_PART
            || comments.len() + vml.len() > *remaining
        {
            return Err(LARGE);
        }
    }
    comments += "</commentList></comments>";
    vml += "</xml>";
    if comments.len().max(vml.len()) > zipped::MAX_PART {
        return Err(LARGE);
    }
    *remaining = remaining
        .checked_sub(comments.len() + vml.len())
        .ok_or(LARGE)?;
    parts.push((format!("xl/comments{id}.xml"), comments));
    parts.push((format!("xl/drawings/notes{id}.vml"), vml));
    append!(types => "<Override PartName=\"/xl/comments{id}.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.comments+xml\"/>\
        <Override PartName=\"/xl/drawings/notes{id}.vml\" ContentType=\"application/vnd.openxmlformats-officedocument.vmlDrawing\"/>");
    Ok(notes.len())
}
