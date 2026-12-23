//! Reading and writing Office charts.

use crate::ops::ChartKind;
use crate::xml::{Doc, El, escape};
use serde::Serialize;

#[derive(Debug, Clone, Default, Serialize)]
pub struct Chart {
    /// `column`, `bar`, `line`, `area`, `pie`, `doughnut`, `scatter` or `other`.
    pub kind: String,
    pub stacked: bool,
    pub percent: bool,
    pub title: String,
    pub legend: bool,
    pub labels: Vec<String>,
    pub series: Vec<Series>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Series {
    pub kind: String,
    pub name: String,
    pub color: Option<String>,
    pub values: Vec<Option<f64>>,
    #[serde(skip)]
    pub name_ref: Option<String>,
    #[serde(skip)]
    pub labels_ref: Option<String>,
    #[serde(skip)]
    pub values_ref: Option<String>,
}

fn points(el: Option<&El>) -> Vec<Option<String>> {
    let Some(cache) = el.and_then(|e| {
        e.find("c:strCache")
            .or_else(|| e.find("c:numCache"))
            .or_else(|| e.find("c:strLit"))
            .or_else(|| e.find("c:numLit"))
            .or_else(|| e.find("c:lvl"))
    }) else {
        return Vec::new();
    };
    let count = cache.child("c:ptCount").and_then(|c| c.num("val")).unwrap_or(0.0).clamp(0.0, 100_000.0) as usize;
    let mut out = vec![None; count];
    for p in cache.named("c:pt") {
        let i = p.num("idx").unwrap_or(0.0) as usize;
        if i < 100_000 {
            if i >= out.len() {
                out.resize(i + 1, None);
            }
            out[i] = p.child("c:v").map(El::text);
        }
    }
    out
}

pub fn read(doc: &Doc, theme: &dyn Fn(&El) -> Option<String>) -> Chart {
    let mut out = Chart { kind: "other".into(), ..Default::default() };
    let Some(chart) = doc.root.child("c:chart") else { return out };
    out.title = chart
        .child("c:title")
        .and_then(|t| t.child("c:tx"))
        .map(|t| t.find("c:v").map(El::text).unwrap_or_else(|| t.text()))
        .unwrap_or_default()
        .trim()
        .to_string();
    out.legend = chart.child("c:legend").is_some();
    let Some(plot) = chart.child("c:plotArea") else { return out };
    for group in plot.els() {
        let kind = match group.name.as_str() {
            "c:barChart" | "c:bar3DChart" => {
                if group.child("c:barDir").and_then(|d| d.attr("val")) == Some("bar") {
                    "bar"
                } else {
                    "column"
                }
            }
            "c:lineChart" | "c:line3DChart" => "line",
            "c:areaChart" | "c:area3DChart" => "area",
            "c:pieChart" | "c:pie3DChart" => "pie",
            "c:doughnutChart" => "doughnut",
            "c:scatterChart" => "scatter",
            _ => continue,
        };
        if out.series.is_empty() {
            out.kind = kind.into();
        }
        let grouping = group.child("c:grouping").and_then(|g| g.attr("val")).unwrap_or_default();
        out.stacked |= matches!(grouping, "stacked" | "percentStacked");
        out.percent |= grouping == "percentStacked";
        for s in group.named("c:ser") {
            let (x, y) = if kind == "scatter" { ("c:xVal", "c:yVal") } else { ("c:cat", "c:val") };
            let reference = |n: &str| s.child(n).and_then(|e| e.find("c:f")).map(El::text);
            let fill = s
                .child("c:spPr")
                .and_then(|p| if kind == "line" { p.child("a:ln").and_then(|l| l.child("a:solidFill")) } else { p.child("a:solidFill") });
            if out.labels.is_empty() {
                out.labels = points(s.child(x)).into_iter().map(Option::unwrap_or_default).collect();
            }
            out.series.push(Series {
                kind: kind.into(),
                name: points(s.child("c:tx"))
                    .into_iter()
                    .flatten()
                    .next()
                    .or_else(|| s.path(&["c:tx", "c:v"]).map(El::text))
                    .unwrap_or_default(),
                color: fill.and_then(theme),
                values: points(s.child(y)).into_iter().map(|v| v.and_then(|v| v.parse().ok())).collect(),
                name_ref: reference("c:tx"),
                labels_ref: reference(x),
                values_ref: reference(y),
            });
        }
    }
    out
}

/// The colours new charts use, chosen to stay apart for colour-blind readers.
pub const PALETTE: [&str; 6] = ["1F5FAE", "DE7326", "7C4FB0", "17A08A", "A8345E", "B5860C"];

/// `themed` charts take the colours of the presentation they are in and change along with its theme.
pub fn write(kind: ChartKind, title: &str, labels: &[String], series: &[Series], labels_ref: Option<&str>, themed: bool) -> String {
    let ink = |i: usize| {
        let i = i % PALETTE.len();
        if themed { format!("<a:schemeClr val=\"accent{}\"/>", i + 1) } else { format!("<a:srgbClr val=\"{}\"/>", PALETTE[i]) }
    };
    let cache = |vals: &[String], tag: &str, code: &str| {
        let pts: String = vals
            .iter()
            .enumerate()
            .filter(|(_, v)| !v.is_empty())
            .map(|(i, v)| format!("<c:pt idx=\"{i}\"><c:v>{}</c:v></c:pt>", escape(v)))
            .collect();
        format!("<c:{tag}>{code}<c:ptCount val=\"{}\"/>{pts}</c:{tag}>", vals.len())
    };
    let pie = kind == ChartKind::Pie;
    let sers: String = series
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let c = ink(i);
            let shape = if kind == ChartKind::Line {
                format!("<c:spPr><a:ln w=\"28575\" cap=\"rnd\"><a:solidFill>{c}</a:solidFill><a:round/></a:ln></c:spPr><c:marker><c:symbol val=\"none\"/></c:marker>")
            } else if pie {
                (0..labels.len()).map(|p| format!("<c:dPt><c:idx val=\"{p}\"/><c:bubble3D val=\"0\"/><c:spPr><a:solidFill>{}</a:solidFill></c:spPr></c:dPt>", ink(p))).collect()
            } else {
                format!("<c:spPr><a:solidFill>{c}</a:solidFill></c:spPr>{}", if kind == ChartKind::Area { "" } else { "<c:invertIfNegative val=\"0\"/>" })
            };
            let name = s.name_ref.as_ref().map(|r| format!("<c:tx><c:strRef><c:f>{}</c:f>{}</c:strRef></c:tx>", escape(r), cache(std::slice::from_ref(&s.name), "strCache", ""))).unwrap_or_default();
            let cat = labels_ref.map(|r| format!("<c:cat><c:strRef><c:f>{}</c:f>{}</c:strRef></c:cat>", escape(r), cache(labels, "strCache", ""))).unwrap_or_default();
            let vals: Vec<String> = s.values.iter().map(|v| v.map(|v| v.to_string()).unwrap_or_default()).collect();
            let val = format!("<c:val><c:numRef><c:f>{}</c:f>{}</c:numRef></c:val>", escape(s.values_ref.as_deref().unwrap_or_default()), cache(&vals, "numCache", "<c:formatCode>General</c:formatCode>"));
            let smooth = if kind == ChartKind::Line { "<c:smooth val=\"0\"/>" } else { "" };
            format!("<c:ser><c:idx val=\"{i}\"/><c:order val=\"{i}\"/>{name}{shape}{cat}{val}{smooth}</c:ser>")
        })
        .collect();
    let ax = "<c:axId val=\"111111111\"/><c:axId val=\"222222222\"/>";
    let body = match kind {
        ChartKind::Column | ChartKind::Bar => {
            let dir = if kind == ChartKind::Bar { "bar" } else { "col" };
            format!(
                "<c:barChart><c:barDir val=\"{dir}\"/><c:grouping val=\"clustered\"/><c:varyColors val=\"0\"/>{sers}<c:gapWidth val=\"70\"/>{ax}</c:barChart>"
            )
        }
        ChartKind::Line => {
            format!("<c:lineChart><c:grouping val=\"standard\"/><c:varyColors val=\"0\"/>{sers}<c:marker val=\"1\"/>{ax}</c:lineChart>")
        }
        ChartKind::Area => format!("<c:areaChart><c:grouping val=\"standard\"/><c:varyColors val=\"0\"/>{sers}{ax}</c:areaChart>"),
        ChartKind::Pie => format!("<c:pieChart><c:varyColors val=\"1\"/>{sers}<c:firstSliceAng val=\"0\"/></c:pieChart>"),
    };
    let (cat_pos, val_pos) = if kind == ChartKind::Bar { ("l", "b") } else { ("b", "l") };
    let line = |c: &str| format!("<c:spPr><a:ln w=\"9525\"><a:solidFill><a:srgbClr val=\"{c}\"/></a:solidFill></a:ln></c:spPr>");
    let order = if kind == ChartKind::Bar { "maxMin" } else { "minMax" };
    let axes = if pie {
        String::new()
    } else {
        format!(
            "<c:catAx><c:axId val=\"111111111\"/><c:scaling><c:orientation val=\"{order}\"/></c:scaling><c:delete val=\"0\"/><c:axPos val=\"{cat_pos}\"/><c:numFmt formatCode=\"General\" sourceLinked=\"0\"/><c:majorTickMark val=\"none\"/><c:minorTickMark val=\"none\"/><c:tickLblPos val=\"low\"/>{}<c:crossAx val=\"222222222\"/><c:crosses val=\"autoZero\"/></c:catAx><c:valAx><c:axId val=\"222222222\"/><c:scaling><c:orientation val=\"minMax\"/></c:scaling><c:delete val=\"0\"/><c:axPos val=\"{val_pos}\"/><c:majorGridlines>{}</c:majorGridlines><c:numFmt formatCode=\"General\" sourceLinked=\"1\"/><c:majorTickMark val=\"none\"/><c:minorTickMark val=\"none\"/><c:tickLblPos val=\"nextTo\"/><c:crossAx val=\"111111111\"/><c:crosses val=\"{}\"/></c:valAx>",
            line("B8BEC8"),
            line("E3E6EB"),
            if kind == ChartKind::Bar { "max" } else { "autoZero" }
        )
    };
    let title_xml = if title.is_empty() {
        "<c:autoTitleDeleted val=\"1\"/>".to_string()
    } else {
        format!(
            "<c:title><c:tx><c:rich><a:bodyPr/><a:p><a:pPr><a:defRPr sz=\"1300\" b=\"1\"/></a:pPr><a:r><a:rPr lang=\"en-US\" sz=\"1300\" b=\"1\"/><a:t>{}</a:t></a:r></a:p></c:rich></c:tx><c:overlay val=\"0\"/></c:title><c:autoTitleDeleted val=\"0\"/>",
            escape(title)
        )
    };
    let legend = if series.len() > 1 || pie { "<c:legend><c:legendPos val=\"b\"/><c:overlay val=\"0\"/></c:legend>" } else { "" };
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<c:chartSpace xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><c:roundedCorners val=\"0\"/><c:chart>{title_xml}<c:plotArea><c:layout/>{body}{axes}</c:plotArea>{legend}<c:plotVisOnly val=\"1\"/><c:dispBlanksAs val=\"gap\"/></c:chart></c:chartSpace>"
    )
}
