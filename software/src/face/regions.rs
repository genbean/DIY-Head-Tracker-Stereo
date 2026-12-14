//! Landmark index sets on the MediaPipe 478-point face mesh.
//! "Right"/"left" are the subject's: the subject's right eye appears on the image's left.

/// Rigid points used for pose: eye corners, nose, cheekbones, glabella and the lower forehead.
/// Excludes lips, jaw/contour, eyebrows, eyelids and irises.
pub const RIGID: &[usize] = &[
    // eye corners (outer R, inner R, inner L, outer L)
    33, 133, 362, 263,
    // nose bridge / dorsum / tip
    168, 6, 197, 195, 5, 4, 1,
    // nose wings (alae) and nostril edges
    98, 327, 129, 358, 64, 294,
    // cheekbones / upper cheeks (below the eyes, above the mouth-moving area)
    116, 345, 123, 352, 50, 280, 117, 346,
    // glabella and lower central forehead
    9, 151, 108, 337,
];

/// More points on the bony parts of the face (forehead, temples, around the eye sockets,
/// cheekbones, the sides of the nose), added to the head model while tracking once they have
/// been measured consistently. They keep enough good points in view when the head turns far
/// enough to hide one eye behind the nose. Excludes lips, jaw, the face outline (it slides
/// over the skin as the head turns), eyelids and eyebrows.
pub const EXTRA: &[usize] = &[
    // forehead
    10, 8, 67, 297, 109, 338, 69, 299, 104, 333, 54, 284, 103, 332, 21, 251,
    // temples and the outer eye sockets
    139, 368, 34, 264, 156, 383, 143, 372,
    // cheekbones and cheeks below the eyes
    111, 340, 118, 347, 119, 348, 100, 329, 101, 330, 36, 266, 47, 277, 142, 371, 126, 355, 120, 349, 121, 350, 128,
    357,
    // sides and bridge of the nose
    3, 248, 51, 281, 45, 275, 44, 274, 122, 351, 193, 417, 188, 412, 114, 343, 217, 437, 174, 399, 236, 456, 198, 420,
    131, 360, 134, 363, 48, 278, 115, 344, 220, 440, 237, 457, 49, 279, 209, 429, 102, 331,
];

/// Points with strong local texture, used as centres for sub-pixel patch alignment.
pub const PATCH_POINTS: &[usize] = &[
    33, 133, 362, 263, // eye corners
    64, 294, 98, 327,  // nostril edges / alae
    4, 168,            // nose tip, bridge
];

/// Eye-corner pair used to measure inter-ocular distance (outer corners).
pub const OUTER_EYE_CORNERS: (usize, usize) = (33, 263);

/// Points that move with expression or blinking (for display only).
pub const MOBILE_HINT: &[usize] = &[
    // lips (outer)
    61, 291, 0, 17, 13, 14,
    // eyelids
    159, 145, 386, 374,
    // eyebrows
    70, 105, 107, 336, 334, 300,
    // chin
    152,
];
