//! SyncTeX lookups: source line -> PDF boxes (forward) and PDF point ->
//! source line (inverse), read from the `.synctex.gz` the worker stores next
//! to each PDF.
//!
//! The file is parsed here instead of running the `synctex` tool: the API
//! never executes a program on compiler output, and needs no TeX install.
//!
//! Format (SyncTeX 1): a preamble (`Input:<tag>:<path>`, `Unit:`, `X Offset:`,
//! `Y Offset:`, `Magnification:`), then `Content:` with one record per line:
//! `{n` / `}n` open/close page n; `[` / `]` vbox, `(` / `)` hbox (open records
//! carry `tag,line:h,v:W,H,D`); `v`/`h` void boxes, `r` rules (same fields);
//! `x`, `k` (kern, `:W`), `g` (glue), `$` (math) points `tag,line:h,v`.
//! `h`/`v` are the reference point (baseline) in TeX scaled points times
//! `Unit`, measured from the page's top-left corner.

use std::collections::HashMap;
use std::io::Read;

/// Scaled points per PDF point (65536 sp/pt × 72.27 pt / 72 bp).
const SP_PER_BP: f64 = 65_781.76;
/// Refuse to inflate synctex data beyond this.
const MAX_UNCOMPRESSED: u64 = 128 * 1024 * 1024;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    VBox,
    HBox,
    Void,
    Point,
}

#[derive(Clone, Copy, Debug)]
struct Node {
    kind: Kind,
    tag: u32,
    line: u32,
    /// Reference point and dimensions in PDF points (y grows downward).
    h: f64,
    v: f64,
    width: f64,
    height: f64,
    depth: f64,
    /// Innermost enclosing hbox (index into the page's nodes).
    parent_hbox: Option<usize>,
}

#[derive(Default)]
struct Page {
    nodes: Vec<Node>,
}

pub struct Synctex {
    /// Input tag -> project-relative path (only inputs inside the project).
    inputs: HashMap<u32, String>,
    pages: HashMap<u32, Page>,
}

/// One rectangle in PDF points, top-left origin.
#[derive(serde::Serialize, Clone, Copy, Debug, PartialEq)]
pub struct PdfBox {
    pub page: u32,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(serde::Serialize, Debug, PartialEq)]
pub struct SourcePos {
    pub file: String,
    pub line: u32,
}

/// Project-relative form of an input path: strip the build's source
/// directory, then `./` and empty segments. None for files outside it
/// (TeX Live classes and packages).
fn relative_input(path: &str, base: &str) -> Option<String> {
    let base = base.trim_end_matches('/');
    let rest = if path.starts_with('/') {
        path.strip_prefix(base)?.strip_prefix('/')?
    } else {
        path
    };
    let parts: Vec<&str> = rest
        .split('/')
        .filter(|s| !s.is_empty() && *s != ".")
        .collect();
    if parts.is_empty() || parts.contains(&"..") {
        return None;
    }
    Some(parts.join("/"))
}

fn parse_num(s: &str) -> Option<f64> {
    s.trim().parse::<f64>().ok()
}

impl Synctex {
    /// Read a gzip-compressed synctex file. `base` is the source directory
    /// the build ran in (stored by the worker in `synctex.base`).
    pub fn from_gz(bytes: &[u8], base: &str) -> Result<Self, String> {
        let mut text = String::new();
        flate2::read::GzDecoder::new(bytes)
            .take(MAX_UNCOMPRESSED)
            .read_to_string(&mut text)
            .map_err(|e| format!("inflate synctex: {e}"))?;
        Ok(Self::parse(&text, base))
    }

    pub fn parse(text: &str, base: &str) -> Self {
        let mut inputs = HashMap::new();
        let mut pages: HashMap<u32, Page> = HashMap::new();
        let mut unit = 1.0f64;
        let mut mag = 1.0f64;
        let mut x_off = 0.0f64;
        let mut y_off = 0.0f64;
        let mut current: Option<u32> = None;
        // Open boxes on the current page: (node index, is hbox).
        let mut stack: Vec<(usize, bool)> = Vec::new();

        for raw in text.lines() {
            let line = raw.trim_end_matches('\r');
            if let Some(rest) = line.strip_prefix("Input:") {
                if let Some((tag, path)) = rest.split_once(':') {
                    if let (Ok(tag), Some(rel)) = (tag.parse::<u32>(), relative_input(path, base)) {
                        inputs.insert(tag, rel);
                    }
                }
                continue;
            }
            if let Some(v) = line.strip_prefix("Unit:") {
                unit = parse_num(v).filter(|u| *u > 0.0).unwrap_or(1.0);
                continue;
            }
            if let Some(v) = line.strip_prefix("Magnification:") {
                mag = parse_num(v).filter(|m| *m > 0.0).map_or(1.0, |m| m / 1000.0);
                continue;
            }
            if let Some(v) = line.strip_prefix("X Offset:") {
                x_off = parse_num(v).unwrap_or(0.0);
                continue;
            }
            if let Some(v) = line.strip_prefix("Y Offset:") {
                y_off = parse_num(v).unwrap_or(0.0);
                continue;
            }
            let mut chars = line.chars();
            let Some(first) = chars.next() else { continue };
            let body = chars.as_str();
            match first {
                '{' => {
                    current = body.trim().parse::<u32>().ok();
                    stack.clear();
                    continue;
                }
                '}' => {
                    current = None;
                    stack.clear();
                    continue;
                }
                ']' | ')' => {
                    stack.pop();
                    continue;
                }
                _ => {}
            }
            let Some(page_no) = current else { continue };
            let kind = match first {
                '[' => Kind::VBox,
                '(' => Kind::HBox,
                'v' | 'h' | 'r' => Kind::Void,
                'x' | 'k' | 'g' | '$' => Kind::Point,
                _ => continue,
            };
            // tag,line[,column]:h,v[:W[,H,D]]
            let mut fields = body.split(':');
            let Some(link) = fields.next() else { continue };
            let mut link_parts = link.split(',');
            let (Some(tag), Some(src_line)) = (
                link_parts.next().and_then(|t| t.trim().parse::<u32>().ok()),
                link_parts.next().and_then(|l| l.trim().parse::<i64>().ok()),
            ) else {
                continue;
            };
            let Some(pos) = fields.next() else { continue };
            let Some((h, v)) = pos.split_once(',') else { continue };
            let (Some(h), Some(v)) = (parse_num(h), parse_num(v)) else { continue };
            let dims: Vec<f64> = fields
                .next()
                .map(|d| d.split(',').filter_map(parse_num).collect())
                .unwrap_or_default();
            let scale = unit * mag / SP_PER_BP;
            let node = Node {
                kind,
                tag,
                line: src_line.max(0) as u32,
                h: h * scale + x_off / SP_PER_BP,
                v: v * scale + y_off / SP_PER_BP,
                width: dims.first().copied().unwrap_or(0.0) * scale,
                height: dims.get(1).copied().unwrap_or(0.0) * scale,
                depth: dims.get(2).copied().unwrap_or(0.0) * scale,
                parent_hbox: stack.iter().rev().find(|(_, is_h)| *is_h).map(|(i, _)| *i),
            };
            let page = pages.entry(page_no).or_default();
            page.nodes.push(node);
            if matches!(kind, Kind::VBox | Kind::HBox) {
                stack.push((page.nodes.len() - 1, kind == Kind::HBox));
            }
        }
        Self { inputs, pages }
    }

    fn tags_for(&self, file: &str) -> Vec<u32> {
        let stem = file.strip_suffix(".tex").unwrap_or(file);
        self.inputs
            .iter()
            .filter(|(_, p)| p.as_str() == file || p.strip_suffix(".tex").unwrap_or(p) == stem)
            .map(|(t, _)| *t)
            .collect()
    }

    fn rect(page: u32, n: &Node) -> PdfBox {
        let (x, w) = if n.width < 0.0 { (n.h + n.width, -n.width) } else { (n.h, n.width) };
        PdfBox {
            page,
            x,
            y: n.v - n.height,
            w,
            h: n.height + n.depth,
        }
    }

    /// PDF boxes typeset from `file`:`line`. When nothing comes from that
    /// exact line (a blank line or comment), the next lines are tried, then
    /// the previous ones. Boxes are on the first page that has a match.
    pub fn forward(&self, file: &str, line: u32) -> Vec<PdfBox> {
        let tags = self.tags_for(file);
        if tags.is_empty() {
            return Vec::new();
        }
        let candidates = (0..=40u32)
            .map(|d| line.saturating_add(d))
            .chain((1..=40u32).filter_map(|d| line.checked_sub(d)));
        for target in candidates {
            let mut page_numbers: Vec<&u32> = self.pages.keys().collect();
            page_numbers.sort();
            for page_no in page_numbers {
                let page = &self.pages[page_no];
                let mut boxes: Vec<PdfBox> = Vec::new();
                for n in &page.nodes {
                    if n.line != target || !tags.contains(&n.tag) {
                        continue;
                    }
                    // A point lights up the typeset line (hbox) it sits in.
                    let shown = match n.kind {
                        Kind::HBox | Kind::Void => Some(*n),
                        _ => n.parent_hbox.map(|i| page.nodes[i]),
                    };
                    if let Some(b) = shown {
                        let r = Self::rect(*page_no, &b);
                        if r.w > 0.0 && r.h > 0.0 && !boxes.contains(&r) {
                            boxes.push(r);
                        }
                    }
                }
                if !boxes.is_empty() {
                    boxes.truncate(50);
                    return boxes;
                }
            }
        }
        Vec::new()
    }

    /// Source position of the material at (`x`, `y`) on `page`.
    pub fn inverse(&self, page: u32, x: f64, y: f64) -> Option<SourcePos> {
        let nodes = &self.pages.get(&page)?.nodes;
        let in_project = |n: &Node| self.inputs.contains_key(&n.tag) && n.line > 0;
        let contains = |n: &Node| {
            let r = Self::rect(page, n);
            x >= r.x && x <= r.x + r.w && y >= r.y && y <= r.y + r.h
        };
        // Innermost (smallest) hbox under the point that holds project text.
        let mut best: Option<(usize, f64)> = None;
        for (i, n) in nodes.iter().enumerate() {
            if n.kind != Kind::HBox || !contains(n) {
                continue;
            }
            let area = n.width.abs() * (n.height + n.depth);
            if best.map_or(true, |(_, a)| area < a) {
                best = Some((i, area));
            }
        }
        let pick = |n: &Node| {
            Some(SourcePos {
                file: self.inputs.get(&n.tag)?.clone(),
                line: n.line,
            })
        };
        if let Some((hbox, _)) = best {
            // The record that starts closest to the left of the point (the
            // material clicked on); the end-of-paragraph glue, tagged with the
            // following source line, only wins past the end of the text.
            let children: Vec<&Node> = nodes
                .iter()
                .filter(|n| n.parent_hbox == Some(hbox) && in_project(*n))
                .collect();
            let child = children
                .iter()
                .filter(|n| n.h <= x)
                .max_by(|a, b| a.h.total_cmp(&b.h))
                .or_else(|| children.iter().min_by(|a, b| a.h.total_cmp(&b.h)))
                .copied();
            if let Some(found) = child.and_then(pick) {
                return Some(found);
            }
            if in_project(&nodes[hbox]) {
                return pick(&nodes[hbox]);
            }
        }
        // Otherwise the nearest project record on the page.
        nodes
            .iter()
            .filter(|n| in_project(*n))
            .min_by(|a, b| {
                let da = (a.h - x).powi(2) + (a.v - y).powi(2);
                let db = (b.h - x).powi(2) + (b.v - y).powi(2);
                da.total_cmp(&db)
            })
            .and_then(pick)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: &str = "/work/cache/p/src";
    // One page: a paragraph line (hbox) from main.tex line 7 with glue from
    // line 8, and a heading from chapters/a.tex line 3.
    const SAMPLE: &str = "SyncTeX Version:1
Input:1:/work/cache/p/src/./main.tex
Input:2:/texlive/texmf-dist/tex/latex/base/article.cls
Input:3:/work/cache/p/src/./chapters/a.tex
Output:pdf
Magnification:1000
Unit:1
X Offset:0
Y Offset:0
Content:
!120
{1
[1,7:4736286,4736286:26673152,40000000,0
(1,7:4736286,9000000:26673152,655360,200000
g1,8:10000000,9000000
k1,7:5000000,9000000:100000
)
(3,3:4736286,12000000:20000000,800000,0
x3,3:4736286,12000000
)
]
}1
Postamble:
";

    #[test]
    fn relative_inputs() {
        assert_eq!(relative_input("/work/cache/p/src/./main.tex", BASE).as_deref(), Some("main.tex"));
        assert_eq!(relative_input("/work/cache/p/src/./ch/a.tex", BASE).as_deref(), Some("ch/a.tex"));
        assert_eq!(relative_input("/texlive/article.cls", BASE), None);
        assert_eq!(relative_input("/work/cache/p/src/../x.tex", BASE), None);
        assert_eq!(relative_input("./main.tex", BASE).as_deref(), Some("main.tex"));
    }

    #[test]
    fn forward_finds_the_typeset_line() {
        let s = Synctex::parse(SAMPLE, BASE);
        let boxes = s.forward("main.tex", 8);
        assert_eq!(boxes.len(), 1);
        let b = boxes[0];
        assert_eq!(b.page, 1);
        assert!((b.x - 72.0).abs() < 0.01, "x = {}", b.x);
        let baseline = 9_000_000.0 / SP_PER_BP;
        assert!((b.y - (baseline - 655_360.0 / SP_PER_BP)).abs() < 0.01);
        assert!(s.forward("chapters/a", 3).len() == 1);
        // Blank line 9 falls back to an earlier line.
        assert!(!s.forward("main.tex", 9).is_empty());
        assert!(s.forward("missing.tex", 1).is_empty());
    }

    #[test]
    fn inverse_maps_a_point_back() {
        let s = Synctex::parse(SAMPLE, BASE);
        let y = 9_000_000.0 / SP_PER_BP - 2.0;
        let pos = s.inverse(1, 10_000_000.0 / SP_PER_BP, y).unwrap();
        assert_eq!(pos, SourcePos { file: "main.tex".into(), line: 8 });
        let pos = s.inverse(1, 80.0, 12_000_000.0 / SP_PER_BP - 1.0).unwrap();
        assert_eq!(pos, SourcePos { file: "chapters/a.tex".into(), line: 3 });
        assert!(s.inverse(2, 10.0, 10.0).is_none());
    }
}
