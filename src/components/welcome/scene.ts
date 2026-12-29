import approach from "./take/rider-approach.webp";
import descent from "./take/rider-descent.webp";
import grab from "./take/rider-grab.webp";
import landed from "./take/rider-landed.webp";
import method from "./take/rider-method.webp";
import takeoff from "./take/rider-takeoff.webp";
import range from "./take/range.webp";
import slope from "./take/slope.webp";
import strip from "./take/strip.webp";
import trackIn from "./take/track-in.webp";
import trackOut from "./take/track-out.webp";

export { strip as stripFrames };

/** The jump's six poses, one per piece: the centre, the picture's size and how far it is turned, in units of the take. */
export const RIDERS = [
  { src: approach, x: 112, y: 604, w: 187.5, h: 146.67, turn: 0 },
  { src: takeoff, x: 330, y: 330, w: 197.5, h: 172.92, turn: 0 },
  { src: grab, x: 588, y: 158, w: 218.75, h: 130, turn: 0 },
  { src: method, x: 852, y: 156, w: 141.25, h: 181.67, turn: 0 },
  { src: descent, x: 1106, y: 326, w: 197.5, h: 175.83, turn: 30 },
  { src: landed, x: 1322, y: 590, w: 177.5, h: 179.17, turn: 0 },
];

/** Flat pictures of the take behind and under the riders, in units. */
export const RANGE = { src: range, x: -110, y: 202, w: 1660, h: 535.74 };
export const SLOPE = { src: slope, x: -110, y: 633.36, w: 1660, h: 126.65 };
export const TRACKS = [
  { src: trackIn, x: -60, y: 653.2, w: 265, h: 34 },
  { src: trackOut, x: 1196, y: 653.9, w: 224, h: 34 },
];
/** Where the first and the last rider touch the snow. */
export const SHADOWS = [
  { x: 26, y: 669, w: 179, h: 18 },
  { x: 1241, y: 671, w: 169, h: 18 },
];

export type Word = "ONE TAKE" | "NICE CUT";
export const LETTER_SIZE = 262;
export const LETTER_TOP = 262;
/** Each letter's left edge and width, kerned as the whole word is. */
export const LETTERS: Record<Word, { char: string; x: number; w: number }[]> = {
  "ONE TAKE": [
    { char: "O", x: 90, w: 204 },
    { char: "N", x: 284.2, w: 202 },
    { char: "E", x: 476.8, w: 161 },
    { char: "T", x: 671.5, w: 180 },
    { char: "A", x: 818.5, w: 200 },
    { char: "K", x: 1017.5, w: 206 },
    { char: "E", x: 1207.4, w: 161 },
  ],
  "NICE CUT": [
    { char: "N", x: 134.9, w: 202 },
    { char: "I", x: 327.5, w: 77 },
    { char: "C", x: 394.7, w: 196 },
    { char: "E", x: 581.6, w: 161 },
    { char: "C", x: 776.3, w: 196 },
    { char: "U", x: 963.2, w: 190 },
    { char: "T", x: 1143.3, w: 180 },
  ],
};

/** The mountains' edge against the sky, which the letters rise from behind. */
export const SKYLINE = "-110,474 -104,474 -85,465 -79,459 -73,459 -67,463 -61,464 -55,470 -49,469 -39,471 -24,477 -21,480 1,477 10,481 16,477 25,478 28,477 40,460 47,459 50,454 62,446 68,453 77,449 80,450 83,455 96,458 114,441 123,437 129,428 136,426 154,402 163,398 169,398 179,404 185,403 194,405 215,425 228,432 240,435 255,433 268,449 271,450 283,445 289,452 295,453 304,460 311,458 323,461 332,458 338,463 341,463 360,455 378,442 381,441 387,449 390,449 400,438 403,438 412,455 415,455 418,450 421,451 427,461 433,455 439,464 449,465 455,458 461,455 464,450 473,445 476,446 482,459 495,468 501,469 513,465 538,452 556,435 559,435 587,414 599,412 611,403 618,402 639,381 645,379 657,380 670,375 676,370 688,367 697,372 716,392 722,395 731,396 750,405 768,409 780,421 796,427 808,428 820,426 839,445 857,445 863,438 869,438 878,445 897,440 918,453 931,464 937,465 952,462 961,466 980,455 992,468 998,466 1001,471 1010,469 1020,471 1038,457 1041,458 1047,454 1057,454 1069,441 1072,440 1078,446 1096,451 1103,448 1106,449 1121,437 1130,434 1146,424 1149,420 1170,417 1189,402 1204,402 1210,405 1219,403 1232,405 1247,416 1299,434 1317,448 1333,451 1339,451 1345,448 1357,455 1364,455 1373,448 1379,446 1385,448 1397,457 1403,453 1410,455 1416,452 1437,467 1453,474 1462,482 1468,484 1480,484 1486,482 1502,489 1511,481 1520,478 1526,482 1535,493 1538,492 1545,498 1548,495"
  .split(" ")
  .map((point) => point.split(",").map(Number) as [number, number]);

/** Every picture decoded, so the opening never waits for one halfway. */
export const loadTake = () =>
  Promise.all(
    [...RIDERS, RANGE, SLOPE, ...TRACKS, { src: strip }].map(({ src }) => {
      const img = new Image();
      img.src = src;
      return img.decode().catch(() => {});
    }),
  );
