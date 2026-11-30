// Ported from Jetpack Compose Material 3 (https://android.googlesource.com/platform/frameworks/support)
// Source: compose/material3/material3/src/commonMain/kotlin/androidx/compose/material3/Slider.kt
//         (ファイル末尾の private な定数) @ 2a941dd11aabd9bb7d2016ed159764b220117c20
//         compose/material3/material3/src/commonMain/kotlin/androidx/compose/material3/InteractiveComponentSize.kt
//         (`minimumInteractiveComponentSize` の 48.dp) @ 2a941dd11aabd9bb7d2016ed159764b220117c20
// Copyright 2022 The Android Open Source Project. Licensed under the Apache License, Version 2.0.
//
// Ported from Material Web (https://github.com/material-components/material-web)
// Source: tokens/versions/latest/sass/_md-comp-slider-xsmall.scss、_md-comp-slider-small.scss、
//         _md-comp-slider-medium.scss、_md-comp-slider-large.scss、_md-comp-slider-xlarge.scss
//         (Google Material 3 34.0.21) @ de5470f7ed6a653457ca8f5cc0e7f7602c7a8391
// Copyright 2026 Google LLC. Licensed under the Apache License, Version 2.0.

//! スライダーの値のうち、Compose のトークンに無いもの
//!
//! トラックの内側の角丸は Compose の実装が持つ固定値から、MD3 Expressive の大きさごとの寸法は Material Web のトークンから転記している

use crate::Dp;

/// トラックの、つまみに向いた側の角丸の半径。`TrackInsideCornerSize`
pub const TRACK_INSIDE_CORNER_SIZE: Dp = Dp(2.0);

/// Compose の `SliderImpl` が `minimumInteractiveComponentSize` で、タッチ操作のためにレイアウト上で確保する最小の寸法の既定値
pub const MINIMUM_INTERACTIVE_SIZE: Dp = Dp(48.0);

/// MD3 Expressive のスライダーの大きさごとの寸法
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SliderSizeTokens {
    /// トラックの高さ (`active-track-height`、`inactive-track-height`)
    pub track_height: Dp,
    /// トラックの外側の端の角丸の半径 (`active-track-shape-leading`、`inactive-track-shape-trailing`)
    pub track_corner: Dp,
    /// つまみの高さ (`active-handle-height`)
    pub handle_height: Dp,
    /// トラックの中に置くアイコンの大きさと、トラックの端からの余白 (`icon-size`、`icon-padding`)。
    /// アイコンを置かない大きさでは `None`
    pub icon: Option<(Dp, Dp)>,
}

/// `md.comp.slider.xsmall`
pub const XSMALL: SliderSizeTokens = SliderSizeTokens {
    track_height: Dp(16.0),
    track_corner: Dp(8.0),
    handle_height: Dp(44.0),
    icon: None,
};

/// `md.comp.slider.small`
pub const SMALL: SliderSizeTokens = SliderSizeTokens {
    track_height: Dp(24.0),
    track_corner: Dp(8.0),
    handle_height: Dp(44.0),
    icon: None,
};

/// `md.comp.slider.medium`
pub const MEDIUM: SliderSizeTokens = SliderSizeTokens {
    track_height: Dp(40.0),
    track_corner: Dp(12.0),
    handle_height: Dp(44.0),
    icon: Some((Dp(24.0), Dp(6.0))),
};

/// `md.comp.slider.large`
pub const LARGE: SliderSizeTokens = SliderSizeTokens {
    track_height: Dp(56.0),
    track_corner: Dp(16.0),
    handle_height: Dp(68.0),
    icon: Some((Dp(24.0), Dp(6.0))),
};

/// `md.comp.slider.xlarge`
pub const XLARGE: SliderSizeTokens = SliderSizeTokens {
    track_height: Dp(96.0),
    track_corner: Dp(28.0),
    handle_height: Dp(108.0),
    icon: Some((Dp(32.0), Dp(8.0))),
};
