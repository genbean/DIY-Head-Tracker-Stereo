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
