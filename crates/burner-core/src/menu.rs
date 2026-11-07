//! Simple DVD-Video menu: a still page with the disc title, a "play all"
//! button and one button per title (8 per page, further pages via
//! back / next buttons), drawn in one of several designs
//! ([`crate::menu_theme`]).
//!
//! The page is rendered by ffmpeg (theme background + `drawtext`) into a
//! 1 s MPEG-2 still; the button highlights are two transparent PNGs (drawn
//! with `drawbox`, so they contain only the few exact colours a DVD
//! subpicture allows) that spumux multiplexes into the menu MPEG. The menu
//! is always 4:3 – on a 16:9 TV it is shown with side bars, and the button
//! positions stay correct on every player.
//!
//! Drawing happens in a square-pixel 768×576 canvas that is scaled to the
//! 720×576 PAL frame (pixel aspect 16:15); button rectangles for spumux are
//! converted to the 720 frame.

use std::path::{Path, PathBuf};

use crate::command::PlannedCommand;
use crate::menu_theme::{HighlightStyle, TextStyle, Theme};

pub const TITLES_PER_PAGE: usize = 8;

// Layout in the 768×576 canvas (inside the TV safe area).
const LEFT: u32 = 72;
const WIDTH: u32 = 624;
const ROW0: u32 = 128;
const PANEL_X: u32 = 56;
const PANEL_W: u32 = 656;
const PANEL_Y: u32 = 112;
const ROW_H: u32 = 38;
const BTN_H: u32 = 36;
const NAV_W: u32 = 200;
const TITLE_CY: u32 = 70;

/// Fonts: the bundled theme fonts in `<tools>/fonts` and a system font as
/// fallback.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FontSet {
    /// `<tools>/fonts`, if present.
    pub dir: Option<PathBuf>,
    /// System (or any available) font used when a theme font is missing.
    pub fallback: PathBuf,
}

impl FontSet {
    /// Path of a theme font file, or the fallback.
    pub fn path_for(&self, file: Option<&str>) -> String {
        let p = file
            .and_then(|f| self.dir.as_ref().map(|d| d.join(f)))
            .filter(|p| p.is_file())
            .unwrap_or_else(|| self.fallback.clone());
        p.to_string_lossy().replace('\\', "/")
    }

    /// Placeholder fonts for dry runs and tests.
    pub fn dummy() -> Self {
        FontSet {
            dir: None,
            fallback: "font.ttf".into(),
        }
    }
}

/// Find fonts: bundled ones in `<tools>/fonts` (Store package) and a
/// system font as fallback.
pub fn find_fonts(local_tools: Option<&Path>) -> Option<FontSet> {
    const SYSTEM: [&str; 4] = [
        "segoeuib.ttf",
        "arialbd.ttf",
        "DejaVuSans-Bold.ttf",
        "Arial Bold.ttf",
    ];
    let dir = local_tools.map(|t| t.join("fonts")).filter(|d| d.is_dir());
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(win) = std::env::var_os("WINDIR") {
        dirs.push(PathBuf::from(win).join("Fonts"));
    }
    dirs.push("/usr/share/fonts/truetype/dejavu".into());
    dirs.push("/usr/share/fonts/TTF".into());
    dirs.push("/System/Library/Fonts/Supplemental".into());
    let system = dirs
        .iter()
        .flat_map(|d| SYSTEM.iter().map(move |f| d.join(f)))
        .find(|p| p.is_file());
    // Without a system font any bundled font will do.
    let fallback = system.or_else(|| {
        let d = dir.as_ref()?;
        std::fs::read_dir(d)
            .ok()?
            .flatten()
            .map(|e| e.path())
            .find(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("ttf")))
    })?;
    Some(FontSet { dir, fallback })
}

/// What a button does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    PlayAll,
    /// Play one title (0-based).
    Title(usize),
    /// Show another menu page (0-based).
    Page(usize),
}

/// Rectangle in the 768×576 canvas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

impl Rect {
    /// Same rectangle in the 720×576 PAL frame, even coordinates
    /// (subpictures are interlaced).
    pub fn to_pal(self) -> Rect {
        let sx = |v: u32| (f64::from(v) * 720.0 / 768.0 / 2.0).round() as u32 * 2;
        let even = |v: u32| v / 2 * 2;
        Rect {
            x: sx(self.x),
            y: even(self.y),
            w: sx(self.w),
            h: even(self.h),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Button {
    pub action: Action,
    pub label: String,
    /// Right-aligned extra text (title duration).
    pub detail: String,
    pub rect: Rect,
    /// Layout row, used for remote-control navigation.
    pub row: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MenuPage {
    pub index: usize,
    pub count: usize,
    pub buttons: Vec<Button>,
}

impl MenuPage {
    /// 1-based button number of an action on this page.
    pub fn button_number(&self, action: Action) -> Option<usize> {
        self.buttons
            .iter()
            .position(|b| b.action == action)
            .map(|i| i + 1)
    }
}

/// Menu page (0-based) that lists title `i`.
pub fn page_of(title: usize) -> usize {
    title / TITLES_PER_PAGE
}

/// Shorten a label to `max` characters (with an ellipsis).
fn truncate(s: &str, max: usize) -> String {
    let s = s.trim();
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut t: String = s.chars().take(max.saturating_sub(1)).collect();
    t = t.trim_end().to_string();
    t.push('…');
    t
}

/// `m:ss` or `h:mm:ss`.
pub fn duration_label(s: f64) -> String {
    let s = s.max(0.0).round() as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

fn case(theme: &Theme, s: &str) -> String {
    if theme.uppercase {
        s.to_uppercase()
    } else {
        s.to_string()
    }
}

/// Lay out all pages for titles with the given names and durations.
pub fn layout(names: &[String], durations: &[f64], theme: &Theme) -> Vec<MenuPage> {
    let count = names.len().div_ceil(TITLES_PER_PAGE).max(1);
    let button = |action, label: String, detail: String, rect, row| Button {
        action,
        label,
        detail,
        rect,
        row,
    };
    (0..count)
        .map(|p| {
            let mut buttons = vec![button(
                Action::PlayAll,
                theme.play_all.to_string(),
                String::new(),
                Rect {
                    x: LEFT,
                    y: ROW0,
                    w: WIDTH,
                    h: BTN_H,
                },
                0,
            )];
            let first = p * TITLES_PER_PAGE;
            let last = (first + TITLES_PER_PAGE).min(names.len());
            for (row, i) in (first..last).enumerate() {
                buttons.push(button(
                    Action::Title(i),
                    case(
                        theme,
                        &format!("{}  {}", i + 1, truncate(&names[i], theme.max_chars)),
                    ),
                    durations
                        .get(i)
                        .map(|&d| duration_label(d))
                        .unwrap_or_default(),
                    Rect {
                        x: LEFT,
                        y: ROW0 + ROW_H * (row as u32 + 1),
                        w: WIDTH,
                        h: BTN_H,
                    },
                    row + 1,
                ));
            }
            let nav_y = ROW0 + ROW_H * (TITLES_PER_PAGE as u32 + 1);
            let nav_row = TITLES_PER_PAGE + 1;
            if p > 0 {
                buttons.push(button(
                    Action::Page(p - 1),
                    theme.back.to_string(),
                    String::new(),
                    Rect {
                        x: LEFT,
                        y: nav_y,
                        w: NAV_W,
                        h: BTN_H,
                    },
                    nav_row,
                ));
            }
            if p + 1 < count {
                buttons.push(button(
                    Action::Page(p + 1),
                    String::new(),
                    theme.next.to_string(),
                    Rect {
                        x: LEFT + WIDTH - NAV_W,
                        y: nav_y,
                        w: NAV_W,
                        h: BTN_H,
                    },
                    nav_row,
                ));
            }
            MenuPage {
                index: p,
                count,
                buttons,
            }
        })
        .collect()
}

/// Remote-control neighbours (1-based button numbers): up, down, left, right.
fn neighbours(page: &MenuPage, i: usize) -> [usize; 4] {
    let mut rows: Vec<usize> = page.buttons.iter().map(|b| b.row).collect();
    rows.dedup();
    let row = page.buttons[i].row;
    let ri = rows.iter().position(|&r| r == row).unwrap_or(0);
    let in_row = |r: usize| -> Vec<usize> {
        (0..page.buttons.len())
            .filter(|&j| page.buttons[j].row == r)
            .collect()
    };
    let same = in_row(row);
    let col = same.iter().position(|&j| j == i).unwrap_or(0);
    let pick = |r: usize| {
        let v = in_row(r);
        v[col.min(v.len() - 1)]
    };
    let up = pick(rows[(ri + rows.len() - 1) % rows.len()]);
    let down = pick(rows[(ri + 1) % rows.len()]);
    let left = same[(col + same.len() - 1) % same.len()];
    let right = same[(col + 1) % same.len()];
    [up + 1, down + 1, left + 1, right + 1]
}

/// spumux project for one page.
pub fn spumux_xml(page: &MenuPage, highlight: &Path, select: &Path) -> String {
    let mut s = String::from("<subpictures format=\"PAL\">\n <stream>\n");
    s += &format!(
        "  <spu force=\"yes\" start=\"00:00:00.00\" highlight=\"{}\" select=\"{}\">\n",
        xml_escape(&highlight.to_string_lossy()),
        xml_escape(&select.to_string_lossy())
    );
    for (i, b) in page.buttons.iter().enumerate() {
        let r = b.rect.to_pal();
        let [up, down, left, right] = neighbours(page, i);
        s += &format!(
            "   <button name=\"b{}\" x0=\"{}\" y0=\"{}\" x1=\"{}\" y1=\"{}\" \
             up=\"b{up}\" down=\"b{down}\" left=\"b{left}\" right=\"b{right}\"/>\n",
            i + 1,
            r.x,
            r.y,
            r.x + r.w,
            r.y + r.h
        );
    }
    s += "  </spu>\n </stream>\n</subpictures>\n";
    s
}

/// Escape a value for an ffmpeg filter option inside a filtergraph:
/// option level (`\ ' : =`), then graph level (`\ ' [ ] , ;`).
pub fn filter_escape(v: &str) -> String {
    let mut level1 = String::new();
    for c in v.chars() {
        if matches!(c, '\\' | '\'' | ':' | '=') {
            level1.push('\\');
        }
        level1.push(c);
    }
    let mut level2 = String::new();
    for c in level1.chars() {
        if matches!(c, '\\' | '\'' | '[' | ']' | ',' | ';') {
            level2.push('\\');
        }
        level2.push(c);
    }
    level2
}

/// [`filter_escape`] for paths (forward slashes, which ffmpeg accepts).
pub fn filter_value(path: &str) -> String {
    filter_escape(&path.replace('\\', "/"))
}

/// One text to draw: its file, style and position.
#[derive(Debug, Clone)]
pub struct MenuText {
    pub file: PathBuf,
    pub contents: String,
    style: TextStyle,
    color: &'static str,
    x: String,
    /// Vertical centre in the canvas.
    cy: u32,
}

/// All texts of a page (texts go into files so no user text ever has to be
/// escaped for ffmpeg). `dir` is where the text files are written.
pub fn page_texts(page: &MenuPage, disc_title: &str, dir: &Path, theme: &Theme) -> Vec<MenuText> {
    let p = page.index + 1;
    let mut texts = vec![MenuText {
        file: dir.join(format!("p{p}_title.txt")),
        contents: case(theme, &truncate(disc_title, theme.title_max_chars)),
        style: theme.title,
        color: theme.title.color,
        x: "(w-tw)/2".into(),
        cy: TITLE_CY,
    }];
    for (i, b) in page.buttons.iter().enumerate() {
        let color = match b.action {
            Action::PlayAll => theme.play_all_color,
            Action::Title(_) => theme.row.color,
            Action::Page(_) => theme.nav_color,
        };
        let cy = b.rect.y + b.rect.h / 2;
        if !b.label.is_empty() {
            texts.push(MenuText {
                file: dir.join(format!("p{p}_b{}.txt", i + 1)),
                contents: b.label.clone(),
                style: theme.row,
                color,
                x: (b.rect.x + 22).to_string(),
                cy,
            });
        }
        if !b.detail.is_empty() {
            let detail_color = if matches!(b.action, Action::Title(_)) {
                theme.detail_color
            } else {
                color
            };
            texts.push(MenuText {
                file: dir.join(format!("p{p}_b{}_d.txt", i + 1)),
                contents: b.detail.clone(),
                style: theme.row,
                color: detail_color,
                x: format!("{}-tw", b.rect.x + b.rect.w - 14),
                cy,
            });
        }
    }
    if page.count > 1 {
        texts.push(MenuText {
            file: dir.join(format!("p{p}_page.txt")),
            contents: case(theme, &format!("Seite {p} / {}", page.count)),
            style: TextStyle {
                size: theme.row.size * 3 / 4,
                border: None,
                ..theme.row
            },
            color: theme.detail_color,
            x: "(w-tw)/2".into(),
            cy: ROW0 + ROW_H * (TITLES_PER_PAGE as u32 + 1) + BTN_H / 2,
        });
    }
    texts
}

fn drawtext(t: &MenuText, fonts: &FontSet) -> String {
    let s = &t.style;
    let mut f = format!(
        "drawtext=fontfile={}:textfile={}:expansion=none:fontsize={}:fontcolor={}:\
         x={}:y_align=font:y={}-(font_a-font_d)/2{:+}",
        filter_escape(&fonts.path_for(s.font)),
        filter_value(&t.file.to_string_lossy()),
        s.size,
        t.color,
        t.x,
        t.cy,
        s.dy
    );
    if let Some((c, w)) = s.border {
        f += &format!(":bordercolor={c}:borderw={w}");
    }
    if let Some((c, o)) = s.shadow {
        f += &format!(":shadowcolor={c}:shadowx={o}:shadowy={o}");
    }
    f
}

/// Bottom edge of the page's panel.
fn panel_bottom(page: &MenuPage) -> u32 {
    page.buttons
        .iter()
        .map(|b| b.rect.y + b.rect.h)
        .max()
        .unwrap_or(ROW0 + BTN_H)
        + 14
}

/// Highlight drawing (`drawbox` list) for buttons in the given frame.
fn highlight_boxes(rects: &[Rect], color: &str, style: HighlightStyle, replace: bool) -> String {
    let rep = if replace { ":replace=1" } else { "" };
    rects
        .iter()
        .map(|r| match style {
            HighlightStyle::Fill => format!(
                "drawbox=x={}:y={}:w={}:h={}:color={color}@0.5:t=fill{rep},\
                 drawbox=x={}:y={}:w=8:h={}:color={color}:t=fill{rep}",
                r.x, r.y, r.w, r.h, r.x, r.y, r.h
            ),
            HighlightStyle::Frame => format!(
                "drawbox=x={}:y={}:w={}:h={}:color={color}:t=4{rep}",
                r.x, r.y, r.w, r.h
            ),
        })
        .collect::<Vec<_>>()
        .join(",")
}

/// Output of [`page_graph`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraphTarget {
    /// 720×576 PAL frame for the DVD.
    Disc,
    /// 768×576 square pixels with button 1 highlighted, for a preview image.
    Preview,
}

/// Filtergraph that renders one page into `[v]`. Input 0 is audio; with
/// `image_background` input 1 is the user's background image.
pub fn page_graph(
    page: &MenuPage,
    texts: &[MenuText],
    theme: &Theme,
    fonts: &FontSet,
    image_background: bool,
    target: GraphTarget,
) -> String {
    let mut g = if image_background {
        "[1:v]scale=768:576:force_original_aspect_ratio=increase:flags=lanczos,crop=768:576,setsar=1"
            .to_string()
    } else {
        (theme.background)()
    };
    g += ",\nformat=rgba";
    let decor = (theme.decor)(fonts);
    if !decor.is_empty() {
        g += ",\n";
        g += &decor;
    }
    if let Some(panel) = theme.panel {
        let h = panel_bottom(page) - PANEL_Y;
        if panel.shadow > 0 {
            g += &format!(
                ",\ndrawbox=x={}:y={}:w={PANEL_W}:h={h}:color=black:t=fill",
                PANEL_X + panel.shadow,
                PANEL_Y + panel.shadow
            );
        }
        g += &format!(
            ",\ndrawbox=x={PANEL_X}:y={PANEL_Y}:w={PANEL_W}:h={h}:color={}:t=fill",
            panel.fill
        );
        if let Some((c, w)) = panel.border {
            g += &format!(",\ndrawbox=x={PANEL_X}:y={PANEL_Y}:w={PANEL_W}:h={h}:color={c}:t={w}");
        }
    }
    for t in texts {
        g += ",\n";
        g += &drawtext(t, fonts);
    }
    if !theme.post.is_empty() {
        g += ",\n";
        g += theme.post;
    }
    match target {
        GraphTarget::Disc => g += ",\nformat=yuv420p,scale=720:576:flags=lanczos,setsar=16/15[v]\n",
        GraphTarget::Preview => {
            let first = [page.buttons[0].rect];
            g += ",\n";
            g += &highlight_boxes(&first, theme.highlight, theme.highlight_style, false);
            g += ",\nformat=yuv420p[v]\n";
        }
    }
    g
}

const SILENCE: &str = "anullsrc=channel_layout=stereo:sample_rate=48000";

fn inputs(c: PlannedCommand, background: Option<&Path>, graph: &Path) -> PlannedCommand {
    let c = c
        .args(["-y", "-hide_banner", "-nostdin", "-loglevel", "error"])
        .args(["-f", "lavfi", "-i", SILENCE]);
    let c = match background {
        Some(img) => c
            .args(["-loop", "1", "-framerate", "25", "-i"])
            .arg(img.to_string_lossy()),
        None => c,
    };
    c.arg("-/filter_complex").arg(graph.to_string_lossy())
}

/// ffmpeg: render one page (`graph` file) into a 1 s MPEG-2 still with
/// silent AC3 audio.
pub fn render_page_command(
    ffmpeg: &Path,
    page: &MenuPage,
    background: Option<&Path>,
    graph: &Path,
    out: &Path,
) -> PlannedCommand {
    let c = PlannedCommand::new(format!("Render DVD menu page {}", page.index + 1), ffmpeg);
    inputs(c, background, graph)
        .args(["-map", "[v]", "-map", "0:a", "-t", "1"])
        .args(["-target", "pal-dvd", "-aspect", "4:3"])
        .args(["-c:a", "ac3", "-b:a", "192k"])
        .arg(out.to_string_lossy())
}

/// ffmpeg: one preview frame (`GraphTarget::Preview` graph) as JPEG to
/// stdout (`out = None`) or as an image file.
pub fn preview_command(
    ffmpeg: &Path,
    background: Option<&Path>,
    graph: &Path,
    out: Option<&Path>,
) -> PlannedCommand {
    let c = inputs(
        PlannedCommand::new("Render menu preview", ffmpeg),
        background,
        graph,
    )
    .args(["-map", "[v]", "-frames:v", "1"]);
    match out {
        Some(p) => c.arg(p.to_string_lossy()),
        None => c.args(["-f", "image2pipe", "-c:v", "mjpeg", "-q:v", "3", "pipe:1"]),
    }
}

/// ffmpeg: highlight + select PNGs (transparent, only exact colours).
pub fn highlight_command(
    ffmpeg: &Path,
    page: &MenuPage,
    theme: &Theme,
    highlight: &Path,
    select: &Path,
) -> PlannedCommand {
    let rects: Vec<Rect> = page.buttons.iter().map(|b| b.rect.to_pal()).collect();
    let graph = format!(
        "[0:v]format=rgba,split[a][b];[a]{}[h];[b]{}[s]",
        highlight_boxes(&rects, theme.highlight, theme.highlight_style, true),
        highlight_boxes(&rects, theme.select, theme.highlight_style, true)
    );
    PlannedCommand::new(
        format!("Draw DVD menu buttons page {}", page.index + 1),
        ffmpeg,
    )
    .args(["-y", "-hide_banner", "-nostdin", "-loglevel", "error"])
    .args(["-f", "lavfi", "-i", "color=c=black@0:s=720x576,format=rgba"])
    .arg("-filter_complex")
    .arg(graph)
    .args(["-map", "[h]", "-frames:v", "1"])
    .arg(highlight.to_string_lossy())
    .args(["-map", "[s]", "-frames:v", "1"])
    .arg(select.to_string_lossy())
}

/// spumux: multiplex the button subpicture into the menu MPEG.
pub fn spumux_command(
    spumux: &Path,
    page: &MenuPage,
    xml: &Path,
    mpg: &Path,
    out: &Path,
) -> PlannedCommand {
    PlannedCommand::new(
        format!("Add DVD menu buttons page {} (spumux)", page.index + 1),
        spumux,
    )
    .env("VIDEO_FORMAT", "PAL")
    .args(["-m", "dvd"])
    .arg(xml.to_string_lossy())
    .with_redirect(mpg, out)
}

/// dvdauthor `<button>` commands for a page. Register use:
/// g0 = 1 while "play all" runs, g1 = button to highlight on return.
pub fn button_commands(page: &MenuPage) -> Vec<String> {
    page.buttons
        .iter()
        .map(|b| match b.action {
            Action::PlayAll => "g0 = 1; jump title 1;".to_string(),
            Action::Title(i) => format!("g0 = 0; jump title {};", i + 1),
            Action::Page(p) => format!("jump menu {};", p + 1),
        })
        .collect()
}

/// `<post>` of title `i` (0-based) of `n`: continue when playing all,
/// otherwise back to the menu page with this title's button highlighted.
pub fn title_post(pages: &[MenuPage], i: usize, n: usize) -> String {
    let page = &pages[page_of(i)];
    let btn = page.button_number(Action::Title(i)).unwrap_or(1) * 1024;
    let back = format!("g1 = {btn}; call vmgm menu {};", page.index + 1);
    if i + 1 < n {
        format!("if (g0 == 1) jump title {}; {back}", i + 2)
    } else {
        format!("if (g0 == 1) {{ g0 = 0; g1 = 1024; call vmgm menu 1; }} {back}")
    }
}

/// Files (text + graph) and the ffmpeg command for a preview image of
/// menu page `page` (0-based, clamped). `out = None` renders a JPEG to stdout.
#[allow(clippy::too_many_arguments)]
pub fn plan_preview(
    ffmpeg: &Path,
    theme: &Theme,
    fonts: &FontSet,
    disc_title: &str,
    names: &[String],
    durations: &[f64],
    background: Option<&Path>,
    page: usize,
    dir: &Path,
    out: Option<&Path>,
) -> (Vec<(PathBuf, String)>, PlannedCommand) {
    let pages = layout(names, durations, theme);
    let page = &pages[page.min(pages.len() - 1)];
    let texts = page_texts(page, disc_title, dir, theme);
    let graph = dir.join("preview_graph.txt");
    let mut files: Vec<(PathBuf, String)> = texts
        .iter()
        .map(|t| (t.file.clone(), t.contents.clone()))
        .collect();
    files.push((
        graph.clone(),
        page_graph(
            page,
            &texts,
            theme,
            fonts,
            background.is_some(),
            GraphTarget::Preview,
        ),
    ));
    (files, preview_command(ffmpeg, background, &graph, out))
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu_theme::{theme, THEMES};

    fn names(n: usize) -> Vec<String> {
        (1..=n).map(|i| format!("Clip {i}")).collect()
    }

    #[test]
    fn layout_pages_and_navigation() {
        let t = theme("classic");
        let pages = layout(&names(3), &[61.0, 3725.0, 5.0], t);
        assert_eq!(pages.len(), 1);
        let p = &pages[0];
        assert_eq!(p.buttons.len(), 4); // play all + 3 titles, no nav
        assert_eq!(p.buttons[1].label, "1  Clip 1");
        assert_eq!(p.buttons[1].detail, "1:01");
        assert_eq!(p.buttons[2].detail, "1:02:05");

        let pages = layout(&names(17), &[], t);
        assert_eq!(pages.len(), 3);
        assert_eq!(pages[0].buttons.last().unwrap().action, Action::Page(1));
        let mid: Vec<Action> = pages[1].buttons.iter().map(|b| b.action).collect();
        assert_eq!(mid[0], Action::PlayAll);
        assert_eq!(mid[1], Action::Title(8));
        assert_eq!(&mid[9..], &[Action::Page(0), Action::Page(2)]);
        assert_eq!(pages[2].buttons.len(), 3); // play all, title 17, back
        assert_eq!(page_of(16), 2);
    }

    #[test]
    fn theme_controls_labels() {
        let pages = layout(&["Ferien am Meer".into()], &[60.0], theme("vhs"));
        assert_eq!(pages[0].buttons[0].label, ">  ALLE ABSPIELEN");
        assert_eq!(pages[0].buttons[1].label, "1  FERIEN AM MEER");
    }

    #[test]
    fn navigation_wraps_and_moves_between_rows() {
        let pages = layout(&names(10), &[], theme("classic"));
        let p = &pages[1]; // play all, titles 9+10, back
        assert_eq!(neighbours(p, 0), [4, 2, 1, 1]);
        assert_eq!(neighbours(p, 2), [2, 4, 3, 3]);
        assert_eq!(neighbours(p, 3), [3, 1, 4, 4]);
        let p = &pages[0]; // ..., title 8 (row 8), next (row 9)
        assert_eq!(neighbours(p, 9), [9, 1, 10, 10]);
    }

    #[test]
    fn pal_rects_are_even_and_scaled() {
        let r = Rect {
            x: 72,
            y: 129,
            w: 624,
            h: 36,
        }
        .to_pal();
        assert_eq!(
            r,
            Rect {
                x: 68,
                y: 128,
                w: 586,
                h: 36
            }
        );
    }

    #[test]
    fn spumux_xml_lists_buttons() {
        let pages = layout(&names(2), &[], theme("classic"));
        let x = spumux_xml(&pages[0], Path::new("hl.png"), Path::new("sel.png"));
        assert!(x.contains("highlight=\"hl.png\" select=\"sel.png\""));
        assert!(x.contains("<button name=\"b1\" x0=\"68\" y0=\"128\" x1=\"654\" y1=\"164\""));
        assert!(x.contains("name=\"b3\""));
        assert!(!x.contains("name=\"b4\""));
    }

    #[test]
    fn filter_values_are_escaped_twice() {
        assert_eq!(filter_value("C:\\Fonts\\a.ttf"), "C\\\\:/Fonts/a.ttf");
        assert_eq!(filter_escape("O'Neil,x"), "O\\\\\\'Neil\\,x");
        assert_eq!(filter_value("plain/path.txt"), "plain/path.txt");
    }

    #[test]
    fn commands_and_posts() {
        let pages = layout(&names(10), &[], theme("classic"));
        assert_eq!(
            button_commands(&pages[0])[..2],
            ["g0 = 1; jump title 1;", "g0 = 0; jump title 1;"]
        );
        assert_eq!(button_commands(&pages[0])[9], "jump menu 2;");
        assert_eq!(
            title_post(&pages, 0, 10),
            "if (g0 == 1) jump title 2; g1 = 2048; call vmgm menu 1;"
        );
        assert_eq!(
            title_post(&pages, 9, 10),
            "if (g0 == 1) { g0 = 0; g1 = 1024; call vmgm menu 1; } g1 = 3072; call vmgm menu 2;"
        );
    }

    #[test]
    fn graphs_for_every_theme() {
        let fonts = FontSet::dummy();
        for t in &THEMES {
            let pages = layout(&names(9), &[30.0; 9], t);
            let texts = page_texts(&pages[0], "Ferien", Path::new("m"), t);
            assert!(texts
                .iter()
                .any(|x| x.contents.to_lowercase() == "seite 1 / 2"));
            let g = page_graph(&pages[0], &texts, t, &fonts, false, GraphTarget::Disc);
            assert!(
                g.contains("textfile=m/p1_title.txt:expansion=none"),
                "{}",
                t.id
            );
            assert!(g.trim_end().ends_with("setsar=16/15[v]"), "{}", t.id);
            let g = page_graph(&pages[0], &texts, t, &fonts, true, GraphTarget::Preview);
            assert!(g.starts_with("[1:v]scale=768:576"));
            assert!(g.trim_end().ends_with("format=yuv420p[v]"));
        }
    }

    #[test]
    fn preview_plan_writes_texts_and_pipes_jpeg() {
        let (files, cmd) = plan_preview(
            Path::new("ffmpeg"),
            theme("arcade"),
            &FontSet::dummy(),
            "Ferien",
            &names(2),
            &[60.0, 70.0],
            None,
            5,
            Path::new("prev"),
            None,
        );
        assert!(files.iter().any(|(_, c)| c == "FERIEN"));
        assert!(files.last().unwrap().0.ends_with("preview_graph.txt"));
        assert!(cmd.args.ends_with(&["pipe:1".to_string()]));
    }

    #[test]
    fn long_names_are_truncated() {
        assert_eq!(truncate("abcdef", 4), "abc…");
        assert_eq!(truncate(" abc ", 4), "abc");
    }
}
