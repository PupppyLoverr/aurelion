use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;

use serde::Deserialize;
use thiserror::Error;

use crate::{Rect, Role, SemanticAction, SemanticNode};

#[derive(Debug, Error)]
pub enum OcrError {
    #[error("OCR image file does not exist: {0}")]
    MissingImage(String),
    #[error("failed to start local OCR backend: {0}")]
    Launch(#[from] std::io::Error),
    #[error("local OCR failed: {0}")]
    Failed(String),
    #[error("invalid OCR output: {0}")]
    Parse(#[from] serde_json::Error),
}

#[derive(Debug, Deserialize)]
struct RawOcrHit {
    text: String,
    x: i32,
    y: i32,
    width: u32,
    height: u32,
}

/// Local OCR fallback for opaque canvases, games, or images where the OS
/// accessibility tree is sparse. Uses macOS Vision on macOS and Tesseract TSV on
/// Linux/Windows.
pub fn recognize_text_nodes(
    image_path: impl AsRef<Path>,
    parent_id: &str,
) -> Result<Vec<SemanticNode>, OcrError> {
    let path = image_path.as_ref();
    if !path.exists() {
        return Err(OcrError::MissingImage(path.display().to_string()));
    }
    #[cfg(target_os = "macos")]
    {
        let hits = run_macos_vision_ocr(path)?;
        Ok(hits_to_nodes(hits, parent_id))
    }
    #[cfg(not(target_os = "macos"))]
    {
        let hits = run_tesseract_tsv(path)?;
        Ok(hits_to_nodes(hits, parent_id))
    }
}

fn hits_to_nodes(hits: Vec<RawOcrHit>, parent_id: &str) -> Vec<SemanticNode> {
    hits.into_iter()
        .enumerate()
        .filter(|(_, hit)| !hit.text.trim().is_empty())
        .map(|(index, hit)| {
            let mut actions = BTreeSet::new();
            actions.insert(SemanticAction::Press);
            SemanticNode {
                id: format!("ocr{}", index + 1),
                parent_id: Some(parent_id.into()),
                role: Role::Text,
                name: hit.text.trim().to_string(),
                value: None,
                bounds: Some(Rect {
                    x: hit.x,
                    y: hit.y,
                    width: hit.width.max(1),
                    height: hit.height.max(1),
                }),
                enabled: true,
                focused: false,
                selected: false,
                actions,
            }
        })
        .collect()
}

#[cfg(target_os = "macos")]
fn run_macos_vision_ocr(path: &Path) -> Result<Vec<RawOcrHit>, OcrError> {
    let script = r#"
import Foundation
import Vision
import AppKit

let path = CommandLine.arguments[1]
guard let img = NSImage(contentsOfFile: path),
      let cg = img.cgImage(forProposedRect: nil, context: nil, hints: nil) else {
    fputs("unable to load image\n", stderr)
    exit(2)
}
let width = Double(cg.width)
let height = Double(cg.height)
var results: [[String: Any]] = []
let req = VNRecognizeTextRequest { req, _ in
    for obs in (req.results as? [VNRecognizedTextObservation]) ?? [] {
        guard let top = obs.topCandidates(1).first else { continue }
        let b = obs.boundingBox
        results.append([
            "text": top.string,
            "x": Int(b.origin.x * width),
            "y": Int((1.0 - b.origin.y - b.size.height) * height),
            "width": max(1, Int(b.size.width * width)),
            "height": max(1, Int(b.size.height * height))
        ])
    }
}
req.recognitionLevel = .fast
let handler = VNImageRequestHandler(cgImage: cg, options: [:])
try handler.perform([req])
let data = try JSONSerialization.data(withJSONObject: results)
print(String(data: data, encoding: .utf8)!)
"#;
    let output = Command::new("swift")
        .args(["-e", script, &path.to_string_lossy()])
        .output()?;
    if !output.status.success() {
        return Err(OcrError::Failed(
            String::from_utf8_lossy(&output.stderr).trim().to_string(),
        ));
    }
    Ok(serde_json::from_slice(&output.stdout)?)
}

#[cfg(not(target_os = "macos"))]
fn run_tesseract_tsv(path: &Path) -> Result<Vec<RawOcrHit>, OcrError> {
    let output = Command::new("tesseract")
        .args([&path.to_string_lossy(), "stdout", "tsv"])
        .output()?;
    if !output.status.success() {
        return Err(OcrError::Failed(
            String::from_utf8_lossy(&output.stderr).trim().to_string(),
        ));
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    Ok(parse_tesseract_tsv(&stdout))
}

#[cfg(any(test, not(target_os = "macos")))]
fn parse_tesseract_tsv(tsv: &str) -> Vec<RawOcrHit> {
    let mut hits = Vec::new();
    for line in tsv.lines().skip(1) {
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() >= 12 {
            let text = cols[11].trim();
            if text.is_empty() {
                continue;
            }
            if let (Ok(x), Ok(y), Ok(w), Ok(h)) = (
                cols[6].parse::<i32>(),
                cols[7].parse::<i32>(),
                cols[8].parse::<u32>(),
                cols[9].parse::<u32>(),
            ) {
                hits.push(RawOcrHit {
                    text: text.to_string(),
                    x,
                    y,
                    width: w,
                    height: h,
                });
            }
        }
    }
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_tesseract_tsv_into_semantic_nodes() {
        let tsv = "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext\n\
                   5\t1\t1\t1\t1\t1\t10\t20\t80\t24\t96\tSubmit\n";
        let hits = parse_tesseract_tsv(tsv);
        let nodes = hits_to_nodes(hits, "w0");
        assert_eq!(nodes.len(), 1);
        assert_eq!(nodes[0].id, "ocr1");
        assert_eq!(nodes[0].name, "Submit");
        assert_eq!(nodes[0].bounds.unwrap().x, 10);
    }

    #[test]
    fn missing_image_fails_cleanly() {
        let err = recognize_text_nodes("/nonexistent/aurelion-ocr.png", "w0").unwrap_err();
        assert!(matches!(err, OcrError::MissingImage(_)));
    }
}
