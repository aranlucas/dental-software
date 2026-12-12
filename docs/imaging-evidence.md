# Imaging metadata and rendering: bounded binary evidence

This report describes software representations and rendering operations in the retained trial `OpenDentBusiness.dll`, SHA-256 `32f7b7269a938d68eaa3976903b348d65e2015a4b75b6231a9e492d3c8dcf4ea`. No target execution, patient image, acquisition device, or vendor service was involved. It does not validate diagnostic performance, physical calibration, or medical interpretation. See [provenance](research.md).

Retained evidence under `.research/evidence/`: `imaging-index.json`, `imaging-transform-index.json`, `OpenDentBusiness.dll-imaging-cil.json`, and `imaging-method-hashes.json`. Eight selected methods have exact token, RVA, file offset, size and CIL SHA-256 entries. `.research/inspect-imaging.py` reproduces their dnfile/dncil extraction. IL offsets below exclude method headers.

## Document and mount representations

Document TypeDef `0x02000894` separately declares the file/patient association, transform parameters and cached content:

| Fields | Actual FieldDefs and types |
|---|---|
| FileName / PatNum | `0x04003392` string / `0x04003391` Int64 |
| IsFlipped / DegreesRotated | `0x04003394` Boolean / `0x04003395` Single |
| CropX / CropY / CropW / CropH | `0x0400339a`–`339d`, Int32 |
| WindowingMin / WindowingMax | `0x0400339e`–`339f`, Int32 |
| MountItemNum | `0x040033a0`, Int64 |
| RawBase64 / Thumbnail | `0x040033a2`–`33a3`, strings |
| IsCropOld | `0x040033a7`, Boolean |

These fields support separate transform metadata; they do not prove that every vendor editing/export path preserves original bytes. The constructor `0x060046f7` only calls its base constructor and does not set transform defaults explicitly.

Mount TypeDef `0x02000880` has patient/category links, Width and Height (`0x0400328b`, `328c`, Int32), colors, and FlipOnAcquire (`3291`, Boolean). MountItem TypeDef `0x02000881` has MountNum (`3294`), Xpos/Ypos (`3295`–`3296`), ItemOrder (`3297`), Width/Height (`3298`–`3299`), RotateOnAcquire (`329a`), and ToothNumbers (`329b`). Position/size/rotation fields here are Int32. Mount-item acquisition rotation and document display rotation are distinct metadata.

## Actual render helper

`ImageHelper.ApplyDocumentSettingsToImage`, MethodDef `0x06003c7a`, has a DICOM-input branch calling `DicomHelper.ApplyWindowing` with the document min/max (`000c`–`0017`). That callee was not inspected; this is not evidence of our supporting DICOM.

For ordinary bitmap rendering, the helper creates a new output bitmap: CropW/CropH when both positive (`004b`–`0072`), otherwise a size computed from the source and rotation through `CalcSizeFit` (`007d`–`00ad`). It creates Graphics from that output (`00b5`), translates to its center (`00ce`), optionally clips to the crop rectangle (`0116`), translates by negative CropX and positive CropY (`0120`–`012e`), rotates by DegreesRotated (`0136`–`013b`), and applies a horizontal mirror matrix with diagonal -1,+1 when IsFlipped (`0142`–`0176`). It translates by negative half source dimensions (`017d`–`0194`) and draws the source into the new bitmap (`01aa`). These are observed matrix API calls, not a fully tested visual ordering contract across all graphics conventions.

The non-DICOM windowing branch normalizes endpoints by255 (`020f`–`022b`) and output byte values by255 (`02c1`–`02c9`), maps below/above endpoints to the output extremes (`02cb`–`0306`), and interpolates the interior (`0339`–`035c`). It rounds rescaled output values before writing bytes (`0366`–`0375`). This is a window-level mapping, not evidence that generic CSS brightness/contrast is equivalent. Pixel format, reversed/equal endpoints, error handling and high-bit-depth fidelity are not fully characterized.

This inspected render path constructs and returns a separate bitmap and contains no persistent file-save call. That supports a derived-render observation for this helper only. Global original preservation, destructive export paths and database/file synchronization remain unverified.

## Annotation coordinates

ImageDraw TypeDef `0x02000398` declares DocNum (`0x040014dd`), MountNum (`14de`), DrawingSegment (`14e1`, string), DrawText (`14e2`), FontSize (`14e3`, Single), DrawType (`14e4`), and vendor/details fields. Vendor-related fields are not proof of local diagnostic functionality.

`ImageDraw.SetDrawingSegment`, `0x06001ef8`, serializes PointF X/Y values as comma-separated pairs with semicolon-separated points (`0021`, `0042`–`007a`), using format `0.#` (`004a`, `006b`). `GetPoints`, `0x06001ef9`, splits that representation (`0012`, `0031`), converts coordinates to Single (`005b`, `0075`), and constructs PointF values (`008a`). The numeric units and patient-space calibration are not established by serialization.

`ImageDraws.ScalePointsToMountItem`, `0x06000f8f`, produces a new point list with coordinates multiplied by its supplied scale (`0020`–`0027`, `0039`–`0040`). `TranslatePointsToMountItem`, `0x06000f90`, produces a new list offset by a supplied point (`0020`–`002d`, `003f`–`004c`). `CalcBitmapScaleToFitMountItem`, `0x06000f8c`, selects a scale using the bitmap-versus-mount aspect comparison (`001e`). Together these provide actual annotation-to-mount transformation evidence; they do not establish normalized [0,1] coordinates or physical distance units.

## Independent implementation review

Our canvas model uses independent normalized coordinates, quarter-turn rotation, separate horizontal/vertical flips and brightness/contrast. It is not a reconstruction of the vendor's arbitrary Single rotation, crop offsets or windowing algorithm. Original file bytes and derived settings should remain distinct; annotations must have an explicit coordinate frame across crop and rotation.

Reviewed `src/imaging.rs`: settings require finite numeric values, positive crop area within [0,1], bounded annotation count/text, known kinds/colors, and Boolean flips. Metadata update whitelists display fields and leaves patient/media/file bytes unchanged. Image-edit versions and metadata snapshots are inserted transactionally with stale-version checks. PNG/JPEG eligibility is enforced; PDF edit instructions are rejected.

A concrete review finding was reported: client-supplied initial document revision could be any positive Int64, while metadata updates initially used unchecked revision+1. Subsequent review confirmed the upload handler now forces revision=1. The metadata increment was still unchecked at the last inspection; checked increment remains recommended for preexisting or malformed stored values. Ran `cargo test imaging --quiet`: 2 passed, 0 failed, with 59 unrelated tests filtered out.

Remaining gaps include valid-image decoding, maximum decoded image dimensions, acquisition/DICOM support, mount editing, precise transform interoperability, physical calibration, pixel-accurate visual tests, annotation persistence across every UI transform, and diagnostic-quality validation. No calibration or diagnostic claim follows from a line annotation or stored scale-like field.
