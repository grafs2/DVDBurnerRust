//! Menu designs ("themes"): fonts, colours, panel, highlight style and a
//! procedurally drawn background (ffmpeg `geq`), mostly in the style of the
//! 80s and 90s – the era many home videos come from.
//!
//! Fonts are file names in `<tools>/fonts` (free fonts, OFL / Apache 2.0,
//! shipped with the app); if one is missing the system font is used.

use crate::menu::{filter_escape, FontSet};

/// How the selected button is marked (DVD subpicture, max. 3 colours).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HighlightStyle {
    /// Translucent bar over the button plus a solid bar on the left.
    Fill,
    /// Rectangle outline (camcorder focus frame, VCR menu).
    Frame,
}

#[derive(Debug, Clone, Copy)]
pub struct TextStyle {
    /// Font file in `<tools>/fonts`; `None` = system font.
    pub font: Option<&'static str>,
    pub size: u32,
    pub color: &'static str,
    /// Outline colour and width.
    pub border: Option<(&'static str, u32)>,
    /// Shadow colour and offset.
    pub shadow: Option<(&'static str, i32)>,
    /// Vertical correction in pixels (fonts place their glyphs differently).
    pub dy: i32,
}

/// Box behind the buttons.
#[derive(Debug, Clone, Copy)]
pub struct Panel {
    pub fill: &'static str,
    pub border: Option<(&'static str, u32)>,
    /// Solid drop shadow offset (black).
    pub shadow: u32,
}

pub struct Theme {
    pub id: &'static str,
    /// German name for the UI.
    pub name: &'static str,
    pub description: &'static str,
    /// Source filter chain producing 768×576 frames (25 fps, 1 s).
    pub background: fn() -> String,
    /// Extra drawing on the RGBA canvas before the buttons (OSD texts …).
    pub decor: fn(&FontSet) -> String,
    /// Filters after all text (scanlines, grain); empty = none.
    pub post: &'static str,
    pub panel: Option<Panel>,
    pub title: TextStyle,
    pub row: TextStyle,
    pub play_all_color: &'static str,
    pub detail_color: &'static str,
    pub nav_color: &'static str,
    pub uppercase: bool,
    /// Longest title name (characters) that fits the row font.
    pub max_chars: usize,
    pub title_max_chars: usize,
    pub play_all: &'static str,
    pub back: &'static str,
    pub next: &'static str,
    pub highlight: &'static str,
    pub select: &'static str,
    pub highlight_style: HighlightStyle,
}

/// RGB `geq` background on a black 768×576 canvas.
fn geq(r: &str, g: &str, b: &str) -> String {
    format!("color=c=black:s=768x576:r=25:d=1,format=rgb24,geq=r='{r}':g='{g}':b='{b}'")
}

fn plain(color: &str) -> String {
    format!("color=c={color}:s=768x576:r=25:d=1")
}

fn none(_: &FontSet) -> String {
    String::new()
}

/// Static decoration text (option- and graph-level escaped).
fn deco_text(
    fonts: &FontSet,
    font: Option<&str>,
    text: &str,
    size: u32,
    color: &str,
    x: &str,
    y: u32,
) -> String {
    format!(
        "drawtext=fontfile={}:text={}:expansion=none:fontsize={size}:fontcolor={color}:x={x}:y={y}",
        filter_escape(&fonts.path_for(font)),
        filter_escape(text)
    )
}

fn boxes(list: &[(u32, u32, u32, u32, &str)]) -> String {
    list.iter()
        .map(|(x, y, w, h, c)| format!("drawbox=x={x}:y={y}:w={w}:h={h}:color={c}:t=fill"))
        .collect::<Vec<_>>()
        .join(",")
}

// ---------------------------------------------------------------- backgrounds

fn bg_vhs() -> String {
    plain("0x1030c8")
}

fn bg_black() -> String {
    plain("black")
}

fn bg_classic() -> String {
    "gradients=s=768x576:n=3:c0=0x0b0120:c1=0x26093f:c2=0x611450:x0=0:y0=0:x1=0:y1=576:\
     speed=0:r=25:d=1"
        .into()
}

/// Synthwave: sky gradient, striped sun, perspective grid.
fn bg_outrun() -> String {
    let sun = "lt(hypot(X-384,Y-250),130)*lt(Y,330)*not(gt(Y,232)*lt(mod(Y-232,18),(Y-232)/10))";
    let grid = "(lt(mod(900/(Y-322),1),0.09)+lt(mod(abs(X-384)/(Y-322)*4.2,1),0.07))";
    let fade = "min(1,(Y-322)/140)";
    geq(
        &format!(
            "if(between(Y,328,332),255,if(lt(Y,330),if({sun},255,12+203*pow(Y/330,2)),\
             if({grid},26+229*{fade},26)))"
        ),
        &format!(
            "if(between(Y,328,332),140,if(lt(Y,330),if({sun},230-170*(Y-120)/210,4+36*pow(Y/330,2)),\
             if({grid},4+42*{fade},4)))"
        ),
        &format!(
            "if(between(Y,328,332),230,if(lt(Y,330),if({sun},70+90*(Y-120)/210,40+100*Y/330),\
             if({grid},46+168*{fade},46)))"
        ),
    )
}

fn bg_sunset() -> String {
    let sun = "lt(hypot(X-384,Y-330),105)*lt(Y,360)*not(gt(Y,300)*lt(mod(Y-300,14),(Y-300)/6))";
    let refl = "lt(mod(Y,9),3)*lt(abs(X-384),100-(Y-360)*0.35)";
    geq(
        &format!("if(lt(Y,360),if({sun},255,if(lt(Y,234),27+228*Y/234,255)),if({refl},255,11))"),
        &format!(
            "if(lt(Y,360),if({sun},230-150*(Y-225)/135,if(lt(Y,234),16+91*Y/234,107+89*(Y-234)/126)),\
             if({refl},120,60-20*(Y-360)/216))"
        ),
        &format!(
            "if(lt(Y,360),if({sun},90+40*(Y-225)/135,if(lt(Y,234),70+37*Y/234,107)),\
             if({refl},150,93-30*(Y-360)/216))"
        ),
    )
}

/// Deterministic star field (shader-style hash, no flicker between frames).
const STAR: &str = "gt(mod(abs(sin(X*12.9898+Y*78.233)*43758.5453),1),0.996)";
const STAR_LIGHT: &str = "(120+135*mod(abs(sin(X*3.7+Y*9.1)*1234.5),1))";

fn bg_arcade() -> String {
    let v = format!("{STAR}*{STAR_LIGHT}");
    geq(&v, &v, &format!("min(255,{v}+{STAR}*20)"))
}

fn bg_memphis() -> String {
    let dot = "lt(hypot(mod(X,120)-30,mod(Y,120)-30),9)";
    let sq = "lt(mod(X+60,120),16)*lt(mod(Y+64,120),16)";
    let zig = "lt(abs(mod(Y,120)-80-(abs(mod(X,40)-20)-10)),2.5)";
    geq(
        &format!("if({dot},255,if({sq},255,if({zig},0,255)))"),
        &format!("if({dot},94,if({sq},205,if({zig},170,243)))"),
        &format!("if({dot},158,if({sq},40,if({zig},160,224)))"),
    )
}

fn bg_chrome() -> String {
    let a = "max(0,1-abs(X-1.3333*Y)/9)";
    let b = "max(0,1-abs(768-X-1.3333*Y)/9)";
    let s = "gt(mod(abs(sin(X*12.9898+Y*78.233)*43758.5453),1),0.998)*200";
    geq(
        &format!("min(255,10*Y/576+230*{a}+60*{b}+{s})"),
        &format!("min(255,4+22*Y/576+40*{a}+220*{b}+{s})"),
        &format!("min(255,12+62*Y/576+220*{a}+255*{b}+{s})"),
    )
}

fn bg_rave() -> String {
    let band = "(lt(Y,36)+gt(Y,540))";
    let stripe = "lt(mod(X+Y,40),20)";
    let grid = "(lt(mod(X,48),1.5)+lt(mod(Y,48),1.5))";
    geq(
        &format!("if({band},if({stripe},255,0),if({grid},10,0))"),
        &format!("if({band},if({stripe},230,0),if({grid},70,0))"),
        &format!("if({band},0,if({grid},10,0))"),
    )
}

fn bg_cartoon() -> String {
    let e = "(70+12*sin(X/23)+60*pow(max(0,sin(X/37)),12))";
    let dot = "lt(hypot(mod(X+40,96)-40,mod(Y+30,96)-40),9)";
    geq(
        &format!("if(lt(Y,{e}),122,if(lt(Y,{e}+6),76,if({dot},142,255)))"),
        &format!("if(lt(Y,{e}),211,if(lt(Y,{e}+6),154,if({dot},63,138)))"),
        &format!("if(lt(Y,{e}),33,if(lt(Y,{e}+6),11,if({dot},217,0)))"),
    )
}

fn bg_camcorder() -> String {
    let v = "max(8,58-46*pow(hypot(X-384,Y-288)/480,2))";
    geq(v, v, &format!("{v}+6"))
}

// ---------------------------------------------------------------- decorations

fn decor_vhs(f: &FontSet) -> String {
    let vt = Some("VT323-Regular.ttf");
    [
        deco_text(f, vt, "PLAY", 36, "white", "56", 14),
        deco_text(f, None, "►", 26, "white", "128", 20),
        deco_text(f, vt, "SP  0:00:00", 36, "white", "712-tw", 14),
    ]
    .join(",")
}

fn decor_arcade(f: &FontSet) -> String {
    let ps = Some("PressStart2P-Regular.ttf");
    [
        deco_text(f, ps, "1UP", 14, "0xff3030", "60", 18),
        deco_text(f, ps, "HI-SCORE 99999", 14, "0xff3030", "(w-tw)/2", 18),
        deco_text(f, ps, "CREDIT 0", 14, "0xff3030", "708-tw", 18),
        deco_text(f, ps, "INSERT COIN", 12, "0xffffff@0.8", "(w-tw)/2", 538),
    ]
    .join(",")
}

fn decor_videotext(f: &FontSet) -> String {
    let vt = Some("VT323-Regular.ttf");
    [
        boxes(&[(0, 44, 768, 56, "0x0000ff")]),
        deco_text(f, vt, "P100  100", 30, "white", "56", 12),
        deco_text(f, vt, "VIDEOTEXT", 30, "0xffff00", "712-tw", 12),
        boxes(&[
            (60, 534, 150, 14, "0xff0000"),
            (226, 534, 150, 14, "0x00ff00"),
            (392, 534, 150, 14, "0xffff00"),
            (558, 534, 150, 14, "0x00ffff"),
        ]),
    ]
    .join(",")
}

fn decor_camcorder(f: &FontSet) -> String {
    let st = Some("ShareTechMono-Regular.ttf");
    // Viewfinder corner brackets, battery symbol.
    let corners = boxes(&[
        (30, 30, 40, 4, "white@0.8"),
        (30, 30, 4, 40, "white@0.8"),
        (698, 30, 40, 4, "white@0.8"),
        (734, 30, 4, 40, "white@0.8"),
        (30, 542, 40, 4, "white@0.8"),
        (30, 506, 4, 40, "white@0.8"),
        (698, 542, 40, 4, "white@0.8"),
        (734, 506, 4, 40, "white@0.8"),
        (686, 52, 6, 10, "white"),
        (650, 54, 8, 6, "white"),
        (660, 54, 8, 6, "white"),
        (670, 54, 8, 6, "white"),
    ]);
    [
        deco_text(f, None, "●", 26, "0xff2020", "62", 46),
        deco_text(f, st, "REC", 28, "white", "94", 46),
        "drawbox=x=646:y=50:w=40:h=14:color=white:t=2".to_string(),
        corners,
    ]
    .join(",")
}

// ---------------------------------------------------------------- the themes

const SYSTEM_TITLE: TextStyle = TextStyle {
    font: None,
    size: 40,
    color: "0xffffff",
    border: None,
    shadow: Some(("0x000000@0.6", 2)),
    dy: 0,
};

pub static THEMES: [Theme; 11] = [
    Theme {
        id: "classic",
        name: "Klassisch",
        description: "Schlicht: Verlauf, Systemschrift",
        background: bg_classic,
        decor: none,
        post: "",
        panel: Some(Panel {
            fill: "0x0a0118@0.72",
            border: Some(("0xff3ea5", 2)),
            shadow: 0,
        }),
        title: TextStyle {
            font: None,
            ..SYSTEM_TITLE
        },
        row: TextStyle {
            font: None,
            size: 26,
            color: "0xffffff",
            border: None,
            shadow: Some(("0x000000@0.6", 2)),
            dy: 0,
        },
        play_all_color: "0xffd36e",
        detail_color: "0xc8b8e8",
        nav_color: "0x9fe8ff",
        uppercase: false,
        max_chars: 38,
        title_max_chars: 30,
        play_all: "»  Alle abspielen",
        back: "«  Zurück",
        next: "Weiter  »",
        highlight: "0xff3ea5",
        select: "0x3ee8ff",
        highlight_style: HighlightStyle::Fill,
    },
    Theme {
        id: "outrun",
        name: "Neon-Highway",
        description: "Synthwave der 80er: Raster, gestreifte Sonne, Neon",
        background: bg_outrun,
        decor: none,
        post: "",
        panel: Some(Panel {
            fill: "0x0b0220@0.62",
            border: Some(("0x2de2e6", 2)),
            shadow: 0,
        }),
        title: TextStyle {
            font: Some("Monoton-Regular.ttf"),
            size: 38,
            color: "0xff2fb9",
            border: None,
            shadow: Some(("0x2de2e6@0.8", 3)),
            dy: 4,
        },
        row: TextStyle {
            font: Some("Audiowide-Regular.ttf"),
            size: 22,
            color: "0xffffff",
            border: None,
            shadow: Some(("0xff2fb9@0.5", 2)),
            dy: 0,
        },
        play_all_color: "0xfff35c",
        detail_color: "0xff9de6",
        nav_color: "0x2de2e6",
        uppercase: false,
        max_chars: 32,
        title_max_chars: 26,
        play_all: "»  Alle abspielen",
        back: "«  Zurück",
        next: "Weiter  »",
        highlight: "0xff2fb9",
        select: "0x2de2e6",
        highlight_style: HighlightStyle::Fill,
    },
    Theme {
        id: "vhs",
        name: "VHS-Rekorder",
        description: "Blauer Videorekorder-Bildschirm mit Bildschirmanzeige",
        background: bg_vhs,
        decor: decor_vhs,
        post: "drawgrid=w=768:h=3:t=1:c=black@0.16,noise=alls=7",
        panel: None,
        title: TextStyle {
            font: Some("VT323-Regular.ttf"),
            size: 60,
            color: "0xffffff",
            border: None,
            shadow: Some(("0x000000@0.35", 3)),
            dy: 0,
        },
        row: TextStyle {
            font: Some("VT323-Regular.ttf"),
            size: 36,
            color: "0xffffff",
            border: None,
            shadow: Some(("0x000000@0.35", 2)),
            dy: 0,
        },
        play_all_color: "0xffff60",
        detail_color: "0xc8d8ff",
        nav_color: "0xffff60",
        uppercase: true,
        max_chars: 40,
        title_max_chars: 34,
        play_all: ">  ALLE ABSPIELEN",
        back: "<  ZURÜCK",
        next: "WEITER  >",
        highlight: "0xffffff",
        select: "0xffff60",
        highlight_style: HighlightStyle::Frame,
    },
    Theme {
        id: "arcade",
        name: "Arcade",
        description: "Spielhalle: Pixelschrift, Sternenhimmel, Highscore-Tafel",
        background: bg_arcade,
        decor: decor_arcade,
        post: "",
        panel: Some(Panel {
            fill: "0x000000@0.7",
            border: Some(("0x2121ff", 4)),
            shadow: 0,
        }),
        title: TextStyle {
            font: Some("PressStart2P-Regular.ttf"),
            size: 28,
            color: "0xffe600",
            border: None,
            shadow: Some(("0xe4002b", 4)),
            dy: 2,
        },
        row: TextStyle {
            font: Some("PressStart2P-Regular.ttf"),
            size: 16,
            color: "0xffffff",
            border: None,
            shadow: None,
            dy: 2,
        },
        play_all_color: "0x00ff66",
        detail_color: "0x00e5ff",
        nav_color: "0xffe600",
        uppercase: true,
        max_chars: 26,
        title_max_chars: 22,
        play_all: ">  ALLE ABSPIELEN",
        back: "<  ZURÜCK",
        next: "WEITER  >",
        highlight: "0xe4002b",
        select: "0xffe600",
        highlight_style: HighlightStyle::Fill,
    },
    Theme {
        id: "memphis",
        name: "Memphis",
        description: "Bunte Muster der 80er: Punkte, Zickzack, Pastell",
        background: bg_memphis,
        decor: none,
        post: "",
        panel: Some(Panel {
            fill: "0xffffff@0.94",
            border: Some(("0x1d1d1b", 4)),
            shadow: 10,
        }),
        title: TextStyle {
            font: Some("Bungee-Regular.ttf"),
            size: 40,
            color: "0xff3e8a",
            border: None,
            shadow: Some(("0x00b4aa", 4)),
            dy: 2,
        },
        row: TextStyle {
            font: Some("Bungee-Regular.ttf"),
            size: 20,
            color: "0x1d1d1b",
            border: None,
            shadow: None,
            dy: 2,
        },
        play_all_color: "0xff3e8a",
        detail_color: "0x6a4ccf",
        nav_color: "0x00968e",
        uppercase: false,
        max_chars: 30,
        title_max_chars: 24,
        play_all: "▶  Alle abspielen",
        back: "◀  Zurück",
        next: "Weiter  ▶",
        highlight: "0x00b4aa",
        select: "0xff3e8a",
        highlight_style: HighlightStyle::Fill,
    },
    Theme {
        id: "sunset",
        name: "Sunset Beach",
        description: "Sonnenuntergang am Meer, geschwungene Leuchtschrift",
        background: bg_sunset,
        decor: none,
        post: "",
        panel: Some(Panel {
            fill: "0x1b1046@0.6",
            border: Some(("0xff6fb5", 2)),
            shadow: 0,
        }),
        title: TextStyle {
            font: Some("Yellowtail-Regular.ttf"),
            size: 64,
            color: "0xff4fa3",
            border: Some(("0xffffff", 2)),
            shadow: Some(("0x1b1046@0.6", 3)),
            dy: 0,
        },
        row: TextStyle {
            font: Some("Righteous-Regular.ttf"),
            size: 24,
            color: "0xffffff",
            border: None,
            shadow: Some(("0x1b1046@0.7", 2)),
            dy: 0,
        },
        play_all_color: "0xffd36e",
        detail_color: "0x7ff5e0",
        nav_color: "0x7ff5e0",
        uppercase: false,
        max_chars: 34,
        title_max_chars: 26,
        play_all: "»  Alle abspielen",
        back: "«  Zurück",
        next: "Weiter  »",
        highlight: "0x2de2c6",
        select: "0xff4fa3",
        highlight_style: HighlightStyle::Fill,
    },
    Theme {
        id: "videotext",
        name: "Videotext",
        description: "Teletext-Seite: schwarzer Grund, Blockfarben, Farbtasten",
        background: bg_black,
        decor: decor_videotext,
        post: "",
        panel: None,
        title: TextStyle {
            font: Some("VT323-Regular.ttf"),
            size: 56,
            color: "0xffff00",
            border: None,
            shadow: None,
            dy: 0,
        },
        row: TextStyle {
            font: Some("VT323-Regular.ttf"),
            size: 36,
            color: "0x00ffff",
            border: None,
            shadow: None,
            dy: 0,
        },
        play_all_color: "0xffff00",
        detail_color: "0x00ff00",
        nav_color: "0xffffff",
        uppercase: false,
        max_chars: 40,
        title_max_chars: 34,
        play_all: ">> Alle abspielen",
        back: "<< Zurück",
        next: "Weiter >>",
        highlight: "0xff00ff",
        select: "0x00ff00",
        highlight_style: HighlightStyle::Fill,
    },
    Theme {
        id: "chrome",
        name: "Chrom & Laser",
        description: "Actionfilm-Look: Chromschrift, Laserstrahlen, Sterne",
        background: bg_chrome,
        decor: none,
        post: "",
        panel: Some(Panel {
            fill: "0x05081c@0.72",
            border: Some(("0xb8c4d8", 2)),
            shadow: 0,
        }),
        title: TextStyle {
            font: Some("RussoOne-Regular.ttf"),
            size: 50,
            color: "0xe8eef8",
            border: Some(("0x1f4fd8", 3)),
            shadow: Some(("0x000000", 5)),
            dy: 0,
        },
        row: TextStyle {
            font: Some("RussoOne-Regular.ttf"),
            size: 22,
            color: "0xd8dee9",
            border: None,
            shadow: Some(("0x000000@0.7", 2)),
            dy: 0,
        },
        play_all_color: "0xffcc33",
        detail_color: "0x7fb2ff",
        nav_color: "0x7fb2ff",
        uppercase: false,
        max_chars: 34,
        title_max_chars: 22,
        play_all: "»  Alle abspielen",
        back: "«  Zurück",
        next: "Weiter  »",
        highlight: "0x2f6bff",
        select: "0xff2fd0",
        highlight_style: HighlightStyle::Fill,
    },
    Theme {
        id: "rave",
        name: "Rave 90",
        description: "90er-Party: Neongrün, Warnstreifen, Filzstift",
        background: bg_rave,
        decor: none,
        post: "",
        panel: Some(Panel {
            fill: "0x000000@0.78",
            border: Some(("0x39ff14", 3)),
            shadow: 0,
        }),
        title: TextStyle {
            font: Some("PermanentMarker-Regular.ttf"),
            size: 50,
            color: "0x39ff14",
            border: None,
            shadow: Some(("0xff00cc", 4)),
            dy: 0,
        },
        row: TextStyle {
            font: Some("PermanentMarker-Regular.ttf"),
            size: 24,
            color: "0xffffff",
            border: None,
            shadow: None,
            dy: 0,
        },
        play_all_color: "0xffe600",
        detail_color: "0xff66ff",
        nav_color: "0x39ff14",
        uppercase: false,
        max_chars: 32,
        title_max_chars: 24,
        play_all: "»  Alle abspielen",
        back: "«  Zurück",
        next: "Weiter  »",
        highlight: "0xff00cc",
        select: "0x39ff14",
        highlight_style: HighlightStyle::Fill,
    },
    Theme {
        id: "cartoon",
        name: "Cartoon-Samstag",
        description: "Samstagmorgen-Trickfilm: Schleim, Orange, Comicschrift",
        background: bg_cartoon,
        decor: none,
        post: "",
        panel: Some(Panel {
            fill: "0x6a1fb5@0.94",
            border: Some(("0x000000", 4)),
            shadow: 8,
        }),
        title: TextStyle {
            font: Some("Bangers-Regular.ttf"),
            size: 60,
            color: "0xffffff",
            border: Some(("0x000000", 4)),
            shadow: Some(("0x6a1fb5", 5)),
            dy: 0,
        },
        row: TextStyle {
            font: Some("Bangers-Regular.ttf"),
            size: 28,
            color: "0xffffff",
            border: Some(("0x000000", 2)),
            shadow: None,
            dy: 0,
        },
        play_all_color: "0xffe14d",
        detail_color: "0xb6ff6b",
        nav_color: "0xb6ff6b",
        uppercase: false,
        max_chars: 38,
        title_max_chars: 28,
        play_all: "»  Alle abspielen",
        back: "«  Zurück",
        next: "Weiter  »",
        highlight: "0x7ad321",
        select: "0xffe14d",
        highlight_style: HighlightStyle::Fill,
    },
    Theme {
        id: "camcorder",
        name: "Camcorder",
        description: "Sucher einer Videokamera: REC, Akku, Fokusrahmen",
        background: bg_camcorder,
        decor: decor_camcorder,
        post: "noise=alls=9",
        panel: Some(Panel {
            fill: "0x000000@0.35",
            border: None,
            shadow: 0,
        }),
        title: TextStyle {
            font: Some("ShareTechMono-Regular.ttf"),
            size: 40,
            color: "0xffffff",
            border: None,
            shadow: Some(("0x000000@0.6", 2)),
            dy: 0,
        },
        row: TextStyle {
            font: Some("ShareTechMono-Regular.ttf"),
            size: 24,
            color: "0xffffff",
            border: None,
            shadow: Some(("0x000000@0.6", 2)),
            dy: 0,
        },
        play_all_color: "0xffd200",
        detail_color: "0xbbbbbb",
        nav_color: "0xffd200",
        uppercase: true,
        max_chars: 36,
        title_max_chars: 28,
        play_all: "»  ALLE ABSPIELEN",
        back: "«  ZURÜCK",
        next: "WEITER  »",
        highlight: "0xffffff",
        select: "0xffd200",
        highlight_style: HighlightStyle::Frame,
    },
];

/// Theme by id; unknown ids fall back to the first (classic).
pub fn theme(id: &str) -> &'static Theme {
    THEMES.iter().find(|t| t.id == id).unwrap_or(&THEMES[0])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_unique_and_lookup_falls_back() {
        let mut ids: Vec<&str> = THEMES.iter().map(|t| t.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), THEMES.len());
        assert_eq!(theme("vhs").name, "VHS-Rekorder");
        assert_eq!(theme("unknown").id, "classic");
    }

    #[test]
    fn backgrounds_are_quoted_single_sources() {
        for t in &THEMES {
            let bg = (t.background)();
            assert!(bg.contains("768x576"), "{}", t.id);
            assert!(!bg.contains(';'), "{}", t.id);
            // geq expressions must stay inside their quotes.
            assert_eq!(bg.matches('\'').count() % 2, 0, "{}", t.id);
        }
    }
}
