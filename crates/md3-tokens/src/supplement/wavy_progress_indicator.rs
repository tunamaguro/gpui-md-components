// Ported from Jetpack Compose Material 3 (https://android.googlesource.com/platform/frameworks/support)
// Source: compose/material3/material3/src/commonMain/kotlin/androidx/compose/material3/WavyProgressIndicator.kt
//         (`WavyProgressIndicatorDefaults`、`IncreasingAmplitudeAnimationSpec`、`DecreasingAmplitudeAnimationSpec`)
//         @ 2a941dd11aabd9bb7d2016ed159764b220117c20
// Copyright 2024 The Android Open Source Project. Licensed under the Apache License, Version 2.0.

//! 波打つ進捗インジケーターの値のうち、Compose の実装が固定値として持つもの

use std::time::Duration;

use crate::motion::{
    CubicBezier, DURATION_LONG2, EASING_EMPHASIZED_ACCELERATE_CUBIC_BEZIER,
    EASING_STANDARD_CUBIC_BEZIER,
};

/// 進んだ割合がこの値以下のとき、決定的なインジケーターは波を平らにする (`indicatorAmplitude`)
pub const AMPLITUDE_FLAT_BELOW: f32 = 0.1;

/// 進んだ割合がこの値以上のとき、決定的なインジケーターは波を平らにする (`indicatorAmplitude`)
pub const AMPLITUDE_FLAT_ABOVE: f32 = 0.95;

/// 波の振れ幅を変える時間。大きくするときと小さくするときで同じ。`MotionTokens.DurationLong2`
pub const AMPLITUDE_DURATION: Duration = DURATION_LONG2;

/// 波の振れ幅を大きくするときのイージング。`MotionTokens.EasingStandardCubicBezier`
pub const AMPLITUDE_INCREASE_EASING: CubicBezier = EASING_STANDARD_CUBIC_BEZIER;

/// 波の振れ幅を小さくするときのイージング。`MotionTokens.EasingEmphasizedAccelerateCubicBezier`
pub const AMPLITUDE_DECREASE_EASING: CubicBezier = EASING_EMPHASIZED_ACCELERATE_CUBIC_BEZIER;

/// 波が 1 波長だけ進む時間。既定の `waveSpeed` は `wavelength` と同じで、1 秒に 1 波長進む
pub const WAVE_PERIOD: Duration = Duration::from_secs(1);
