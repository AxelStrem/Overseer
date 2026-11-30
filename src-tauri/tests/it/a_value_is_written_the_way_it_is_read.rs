//! A colour, a size and a border are written as the document spells them, by every place that
//! turns one into text: the writer, a formula, a sort. A border that does not read as a style, a
//! size and a colour is not made into a black one.

use crate::common::shared;
use overseer::app_api;
use overseer::file_ops::OverseerFileHandler;
use overseer::types::{BorderStyle, Color, CssSize, OverseerNode, OverseerValue};

fn find<'a>(nodes: &'a [OverseerNode], name: &str) -> Option<&'a OverseerNode> {
    for n in nodes {
        if n.name == name {
            return Some(n);
        }
        if let Some(f) = find(&n.children, name) {
            return Some(f);
        }
    }
    None
}

fn first_param(source: &str, key: &str) -> OverseerValue {
    let (_rest, nodes) = overseer::parser::parse_document(source).expect("parse");
    nodes[0].parameters.get(key).cloned().unwrap_or_else(|| panic!("no {key}"))
}

fn written(source: &str) -> String {
    let (_rest, nodes) = overseer::parser::parse_document(source).expect("parse");
    OverseerFileHandler::serialize_nodes(&nodes).expect("serialize")
}

const SIZES: [(&str, CssSize); 9] = [
    ("16px", CssSize::Pixels(16.0)),
    ("120%", CssSize::Percentage(120.0)),
    ("1.5em", CssSize::Em(1.5)),
    ("2rem", CssSize::Rem(2.0)),
    ("50vw", CssSize::ViewportWidth(50.0)),
    ("50vh", CssSize::ViewportHeight(50.0)),
    ("auto", CssSize::Auto),
    ("fit-content", CssSize::FitContent),
    ("2fr", CssSize::Fraction(2.0)),
];

fn colors() -> Vec<(&'static str, Color)> {
    vec![
        ("#FF0000", Color::Hex("#FF0000".to_string())),
        ("#abc", Color::Hex("#abc".to_string())),
        ("teal", Color::Named("teal".to_string())),
        ("rgb(0.2, 0.8, 0.5)", Color::Rgb(0.2, 0.8, 0.5)),
    ]
}

#[test]
fn every_size_is_text_that_reads_back_as_the_same_size() {
    for (text, size) in SIZES {
        assert_eq!(size.to_string(), text);
        let source = format!("div d (width={text}) {{\n}}\n");
        assert_eq!(first_param(&source, "width"), OverseerValue::CssSize(size), "{text}");
        assert_eq!(written(&source), source, "{text}");
    }
}

#[test]
fn every_colour_is_text_that_reads_back_as_the_same_colour() {
    for (text, color) in colors() {
        assert_eq!(color.to_string(), text);
        let source = format!("div d (background-color={text}) {{\n}}\n");
        assert_eq!(first_param(&source, "background-color"), OverseerValue::Color(Box::new(color)), "{text}");
        assert_eq!(written(&source), source, "{text}");
    }
}

#[test]
fn every_border_is_text_that_reads_back_as_the_same_border() {
    let mut borders = vec![
        ("none".to_string(), BorderStyle::None),
        ("default".to_string(), BorderStyle::Default),
    ];
    for (size_text, size) in SIZES {
        for (color_text, color) in colors() {
            borders.push((format!("solid {size_text} {color_text}"), BorderStyle::Solid(size.clone(), color.clone())));
            borders.push((format!("dashed {size_text} {color_text}"), BorderStyle::Dashed(size.clone(), color.clone())));
            borders.push((format!("dotted {size_text} {color_text}"), BorderStyle::Dotted(size.clone(), color)));
        }
    }
    for (text, border) in borders {
        assert_eq!(border.to_string(), text);
        let source = format!("div d (border={text}) {{\n}}\n");
        assert_eq!(first_param(&source, "border"), OverseerValue::BorderStyle(Box::new(border)), "{text}");
        assert_eq!(written(&source), source, "{text}");
    }
}

#[test]
fn a_border_with_a_colour_that_is_not_one_is_kept_as_written_not_made_black() {
    for text in ["solid 1px #abcd", "dashed 1px #4b0a0aff", "dotted 3px nocolour"] {
        let source = format!("div d (border={text}, width=2px) {{
}}
");
        let (_rest, nodes) = overseer::parser::parse_document(&source).expect("parse");
        assert_eq!(
            nodes[0].parameters.get("border"),
            Some(&OverseerValue::String(text.to_string())),
            "{text}"
        );
        assert_eq!(nodes[0].parameters.get("width"), Some(&OverseerValue::CssSize(CssSize::Pixels(2.0))), "{text}");
    }
}

#[test]
fn a_formula_turns_a_size_a_colour_and_a_border_into_the_text_the_document_writes() {
    let _shared = shared();
    let document = "tab t (label=\"T\") {
    div d (width=1.5em, background-color=rgb(0.2, 0.8, 0.5), border=dashed 2px #abc) {
    }
    string size = $(\"\" + d/width)
    string color = $(\"\" + d/background-color)
    string border = $(\"\" + d/border)
}
";
    let nodes = app_api::load_document(document.to_string()).expect("open");
    let computed = |name: &str| find(&nodes, name).expect(name).parameters.get("_computed_value").cloned();
    assert_eq!(computed("size"), Some(OverseerValue::String("1.5em".to_string())));
    assert_eq!(computed("color"), Some(OverseerValue::String("rgb(0.2, 0.8, 0.5)".to_string())));
    assert_eq!(computed("border"), Some(OverseerValue::String("dashed 2px #abc".to_string())));
}
