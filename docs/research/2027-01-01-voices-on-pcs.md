# The natural voices and a voice of one's own on Windows and Linux (1 Jan 2027)

What was measured before Nuzky offered MOSS-TTS Local 1.5 and Ming 3.0 off the Mac. Work by Claude Opus 5.6 for `crates/vision/src/speak/natural.rs` and `packaging/speaker`. Everything here was **run** on a Radeon RX 6800 XT (16 GB) and a Ryzen 7 5800X3D with 32 GB, Arch Linux, Mesa 26.3, unless it says otherwise. Other work kept the processor busy at times (load 7 to 40 on 16 threads; 7 for the times on the processor), so times are too long rather than too short. An agent cannot hear; Whisper large-v3-turbo wrote down the words, and Ming's own 192 numbers said how alike two voices are, 1 at the most.

## How fast and how much memory

| | Speech | Made in | Memory |
|---|---|---|---|
| MOSS on the card | 7.3 and 7.7 s | 3.2 and 3.3 s | 6.5 GB of the card, 0.8 GB of the computer |
| MOSS on the processor, 4 threads | 2.6 s | 11.9 s | 6.6 GB |
| Ming on the card | 69 s in 24 sentences | 27 s | 1.8 GB of the card |
| Ming on the processor, 8 cores and 4 | 18 s in 6 sentences | 18 s both | 2.0 GB |
| The same on 2 cores, 4 threads | 18 s | 30 s | 2.0 GB |

The memory is what the program itself held after each of seven texts of up to 265 letters, and it did not grow. Loading MOSS takes 8 to 15 s and Ming 1 to 3 s. Through Nuzky itself, with loading, listening to every word and captions, 35 s of Czech took 35 s and 33 s of English 36 s, about what a Mac with an M4 Pro takes.

So MOSS is not offered on a processor: a minute of speech would take nearly five. Ming is, where there is no card for it.

On Windows itself it was run on a GitHub runner, Windows Server 2022 with four threads of an EPYC 9V45 and no graphics driver: nuzky-speaker starts, names the processor, and Ming read 2.0 s of speech in 3.7 s. MOSS took 571 s for 5.0 s there.

## The same voices as on the Mac

The same sentences of each voice, as the sample made on the Mac that comes with Nuzky, and twice on the card:

| | Like the Mac's sample | The two from the card, like each other | Most like another voice |
|---|---|---|---|
| Owen | 0.93, 0.92 | 0.95 | 0.58 |
| Grace | 0.89, 0.92 | 0.89 | 0.45 |
| Miles | 0.91, 0.90 | 0.88 | 0.57 |
| Nora | 0.94, 0.95 | 0.94 | 0.62 |
| Eliška | 0.88, 0.88 | 0.87 | 0.50 |
| Jakub | 0.87, 0.87 | 0.95 | 0.53 |
| Ondřej | 0.89, 0.87 | 0.91 | 0.54 |
| Tereza | 0.82, 0.87 | 0.91 | 0.36 |

The card is about as like the Mac as it is like itself. Whisper heard 2 of 296 words of the card wrong, and 6 of 148 of the Mac's. Ming followed two recordings with a likeness of 0.82 and 0.76 on the card and 0.82 and 0.77 on the processor.

## What had to change

- **No quick products of whole numbers.** With Vulkan's integer dot product, which ggml uses where the card has it, every sample Ming computed on this card was no number. Without it both models are right and no slower. Turning off 16-bit floats, cooperative matrices or ggml's fusing of steps did not help. nuzky-speaker refuses to answer with such sound, and Nuzky then goes on on the processor.
- **What does not fit goes to the computer's memory** (`GGML_VK_ALLOW_SYSMEM_FALLBACK`), so a browser or a game beside it makes the voice slower instead of ending it.

## Where they are offered

Every step of speech goes through the whole model, so memory sets the speed: going through 256 MB of weights, the card managed 454 to 467 GB/s in six runs, and reads 2.3 times as fast as it speaks. From there, 90 GB/s is where a minute of speech takes about two, and that is the least Nuzky asks of graphics. nuzky-speaker measures it in a quarter of a second on the computer it runs on. On the processor the same measure swung from 7 to 54 GB/s with what else was running, so there it is not used.

| | The natural voices | A voice of one's own |
|---|---|---|
| A graphics card | 8 GB of its own | 4 GB of its own, else the processor |
| Graphics that share the memory | a computer with 16 GB | a computer with 16 GB, else the processor |
| How fast either goes through the model | 90 GB/s | 90 GB/s, else the processor |
| The processor | AVX2 | AVX2, 4 threads, 8 GB of memory |

## Not known

- NVIDIA and Intel graphics, any graphics on Windows, and cards slower than this one: the speed there is reckoned from this one, not measured.
- A card with exactly 8 GB: the model leaves 2 GB of it to everything else, but how much slower it gets when other programs take more than the rest was not measured.
- How they sound to a person. The maintainer judged the Mac's.
