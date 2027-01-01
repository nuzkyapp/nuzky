# Memory that captions take on a phone (1 Jan 2027)

Measured by Claude Opus 5.6 to decide which caption models a phone with 4 GB of memory (iPhone 11, 12 and 13, many Android phones) gets. Until now a model over 400 MB needed a phone with 6 GB, which nobody had measured.

## Decision

- **Most accurate stays off on phones with less than 5 GB of memory.** The engine alone takes 1.83 GB at its peak with it, and iOS ends the app at about 2.07 GB there. That leaves too little for the rest of the app.
- **Those phones get Balanced in 8 bits** (`small-q8_0`, 264 MB) in place of Fast. It writes as well as Balanced and takes 270 MB less.
- **Where it gets a third of the words or more wrong, in Czech and Slovak, the phone says that it does not have the memory for captions in that language.**

## What the engine takes

The phone's engine (`crates/mobile`, release build) on an Apple M4 Pro with what a phone leaves out turned off: hearing several stretches for the word timing at once, and hearing them while Whisper still runs. A project with one vertical 1080p HEVC video with 13 minutes of Czech speech is open and its preview has just played. The memory is what iOS counts, `phys_footprint`, read every 100 ms.

| Stage, with Most accurate | Memory |
|---|---|
| The project is open, before recognition | 0.54 to 0.72 GB |
| Whisper recognises | 1.35 GB |
| The word timing model measures the words | 1.0 to 1.4 GB |
| Whisper hears a few restarts again beside the word timing model | **1.83 GB** |

Recognition by itself (`nuzky-analyze words`, 12 minutes of Czech), at its peak:

| Model | File | Memory |
|---|---|---|
| Balanced in 5 bits, `small-q5_1` | 190 MB | 489 MB |
| Balanced in 8 bits, `small-q8_0` | 264 MB | 587 MB |
| Balanced, `small` | 488 MB | 853 MB |
| Most accurate, `large-v3-turbo-q5_0` | 574 MB | 891 MB |

The whole app with its screens, in the simulator of an iPhone 13 told that it has 4 GB, held at most 887 MB while it made captions of a 24-second English video with Balanced in 8 bits and measured the words.

Not measured: a real iPhone. The simulator and a Mac have no such limit, and the simulator recognises on the processor, where an iPhone uses its graphics card. The tables leave out the screens of the app, which take memory too.

## What iOS allows

Apple publishes no numbers. People who measured them found about 2068 MB on an iPhone 11, 2090 on a 12 and 2091 on a 13 ([list](https://github.com/theaakashb/Murmur/pull/199)). Nuzky has the entitlement `increased-memory-limit`; on an iPhone 12 it added about 250 MB ([measured about 2022](https://en.imzlp.com/posts/56381/)), and the iPhone 11 is said to get nothing ([article](https://zenn.dev/mtfum/articles/ios_memory_entitlements?locale=en)). None of it was checked with Nuzky.

## Measuring it on a real iPhone

Every recognition on a phone writes a line into Nuzky's log: "Recognising speech with … held at most … MB of memory of about … MB the system allows". So no tools are needed:

1. Install Nuzky from TestFlight. On an iPhone 17 choose Most accurate under Settings › Captions model.
2. Open a project with a video of 10 minutes or more of speech and choose Generate captions. Keep Nuzky on the screen until they are there.
3. Open Settings › Report a bug and read the line in the report it makes, or send the report.

The iPhone 17 says how much the whole app takes at its peak. Any captions on an iPhone 13, with Balanced, say how much the system allows there. Most accurate can be turned on for 4 GB iPhones once the first number is at least 300 MB under the second. Two changes would lower the peak first: dropping the word timing model before Whisper hears restarts again, which takes it from 1.83 to about 1.4 GB, and closing the preview for the time of the recognition. With it has to come a guard: when the system ends Nuzky during a recognition, the next start says so and does not use the large model by itself again.

Android is judged on its own: it has no such limit for an app, but ends the largest ones when the whole phone runs short, so there the border stays at 5 GB.
