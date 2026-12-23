# Cutting any object out of a clip (23 Dec 2026)

Research by Claude Opus 5.6 for `crates/vision/src/object.rs` and `crates/engine/src/object.rs`. **Run** marks what was measured here, **Read** what comes from elsewhere.

## Decision

- **EdgeTAM** (Meta, CVPR 2025), a small relative of SAM 2 that follows what a few points select through a video. Its repository puts Apache-2.0 on the code and the weights ([facebookresearch/EdgeTAM](https://github.com/facebookresearch/EdgeTAM), [facebook/EdgeTAM](https://huggingface.co/facebook/EdgeTAM)), which goes into a GPL-3.0 app and asks nothing of the videos made with it, commercial ones included. 70 MB in four ONNX parts.
- **Not SAM 2.1 tiny** (Apache-2.0 too): 168 to 190 MB, and its picture encoder alone is seven times as large. **Not SAM 3**: its own licence restricts what it may be used for. **Not RMBG** or other models for non-commercial use.
- **Taken from a ready export**, the Jackson Laboratory's, in the copy ClickUp keeps with a decoder that answers all four outlines. **Run**: driven as `crates/vision/src/object.rs` drives them, the four parts gave the same outline as the original weights in PyTorch on 20 frames of two clips (overlap 1.0000, values within 0.001 of each other).
- **Nothing from Concat.** The idea of painting over an object is its; its code and shaders (AGPL-3.0) were not read.

## How it works

1. Points of the brush select the object in the marked frame. The network then looks at the frame a second time with that outline remembered, which clears it up. **Run**: its own estimate of the fit rose from 0.85 to 0.96 on a dog, 0.93 to 0.98 on a bicycle pump and 0.55 to 0.79 on a rack of bread. A point the network ignores gets a small dot of its own, so a correction always shows. Asked again with points to erase, the network also let go of a dog's legs when a piece of the car behind it was erased, so only the connected piece under the brush goes and the rest stays as it was.
2. Every other frame is outlined from the marked one and the last six, outwards from the mark in both directions.
3. The network answers on a grid of 256 × 256. The grid says which side of an edge a pixel is on, and a guided filter puts the edge where the picture has it.
4. A frame follows the nearest mark alone. Letting all marks into the memory of every frame, as SAM 2 does, would make the whole clip again for each correction.
5. Below 0.7 of the network's own estimate a frame counts as not sure; when it says the object is not there, as not seen.

## Measured

Following in the app on an M4 Pro (**run**, one or two runs each, while other work used half the processor):

| Clip | Length | Takes | For a second of video |
|---|---|---|---|
| A dog walking behind a pole and past parked cars, 1280 × 720, 24 fps | 16.8 s | 47 and 52 s | 3 s |
| A bicycle pump, filmed by hand, 1080 × 1920, 60 fps | 12.7 s | 51 s | 4 s |
| A rack of bread on a cyclist's head in traffic, 1080 × 1920, 30 fps | 10.4 s | 46 s | 4.4 s |

With another program on the graphics chip at the same time, here speech recognition, the same clips took 115 to 136 s. The third is the hard one: the rack grows from a tenth of the picture to all of its width, blurs, turns round and shrinks to a speck.

What one frame takes, by its parts (**run**, M4 Pro, median): bringing the memory into the frame 56 ms, the outline 17, its edges and saving 19, remembering it 9, so about 0.1 s a frame. The picture encoder runs beside them. The three parts whose inputs keep one size run on the graphics chip through Core ML, two to six times as fast as on the processor and within 0.0001 of it. Elsewhere all run on the processor: 0.2 to 0.25 s a frame on the same computer, not measured on Windows or Linux.

A stroke shows in 0.2 to 0.35 s once the frame is read, which takes about 1.4 s the first time.

## Where it falls short

- One selection a clip. Two things far apart may be selected together, but are followed as one.
- Very thin parts, such as a leash or the wires of a rack, come and go.
- Fast motion blur has no soft edge of its own; hair is cut at the outline, less finely than the person's matte.
- An object cut in two by the edge of the frame comes back as one, but a very similar one beside it may be taken for it; then the part has to be marked by hand.
