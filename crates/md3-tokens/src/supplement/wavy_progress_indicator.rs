// Ported from Jetpack Compose Material 3 (https://android.googlesource.com/platform/frameworks/support)
// Source: compose/material3/material3/src/commonMain/kotlin/androidx/compose/material3/WavyProgressIndicator.kt
//         (`WavyProgressIndicatorDefaults`、`IncreasingAmplitudeAnimationSpec`、`DecreasingAmplitudeAnimationSpec`)
//         compose/material3/material3/src/commonMain/kotlin/androidx/compose/material3/internal/CircularWavyProgressModifiers.kt
//         (`CircularShapes`、`CircularIndeterminateBaseRotation`、`MinCircularVertexCount`、
//         `MinHandoffDurationMillis`、`MaxHandoffDurationMillis`)
//         compose/material3/material3/src/commonMain/kotlin/androidx/compose/material3/internal/LinearWavyProgressModifiers.kt
//         (`HandoffMaxPlaybackSpeed`、`HandoffPlaybackRampMillis`)
//         @ 2a941dd11aabd9bb7d2016ed159764b220117c20
// Copyright 2024 The Android Open Source Project. Licensed under the Apache License, Version 2.0.
// Copyright 2025 The Android Open Source Project. Licensed under the Apache License, Version 2.0.

//! 波打つ進捗インジケーターの値のうち、Compose の実装が固定値として持つもの

use std::time::Duration;

use crate::motion::{
    CubicBezier, DURATION_LONG2, DURATION_LONG4, DURATION_MEDIUM2,
    EASING_EMPHASIZED_ACCELERATE_CUBIC_BEZIER, EASING_EMPHASIZED_DECELERATE_CUBIC_BEZIER,
    EASING_LINEAR_CUBIC_BEZIER, EASING_STANDARD_CUBIC_BEZIER,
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

/// 円の波の頂点の数の最小値 (`MinCircularVertexCount`)。頂点の数は円周を波長で割って丸めた数で、これより少なくしない
pub const CIRCULAR_MIN_VERTEX_COUNT: usize = 5;

/// 円の波を作る星形の、外側の半径に対する内側の半径の比 (`CircularShapes.update` の `innerRadius`)
pub const CIRCULAR_STAR_INNER_RADIUS: f32 = 0.75;

/// 円の波を作る星形の外側の頂点の丸めの半径と smoothing (`CircularShapes.update` の `rounding`)
pub const CIRCULAR_STAR_ROUNDING: (f32, f32) = (0.35, 0.4);

/// 円の波を作る星形の内側の頂点の丸めの半径と smoothing (`CircularShapes.update` の `innerRounding`)
pub const CIRCULAR_STAR_INNER_ROUNDING: (f32, f32) = (0.5, 0.0);

/// 不確定の円の回転に加える角度 (度) (`CircularIndeterminateBaseRotation`)
pub const CIRCULAR_INDETERMINATE_BASE_ROTATION_DEGREES: f32 = 90.0;

/// 直線が不確定から決定的へ切り替わるとき、残りの周期を流す速さの上限 (通常の速さに対する倍率) (`HandoffMaxPlaybackSpeed`)
pub const LINEAR_HANDOFF_MAX_PLAYBACK_SPEED: f32 = 2.5;

/// 直線が不確定から決定的へ切り替わるとき、残りの周期を流す速さを上限まで上げる時間 (`HandoffPlaybackRampMillis`)
pub const LINEAR_HANDOFF_PLAYBACK_RAMP: Duration = Duration::from_millis(150);

/// 直線が決定的に切り替わった後、進んだ部分と終端の点を伸ばす時間 (`WavyProgressIndicatorDefaults.ProgressAnimationSpec`)
pub const LINEAR_HANDOFF_DURATION: Duration = DURATION_LONG2;

/// 直線が決定的に切り替わった後、進んだ部分と終端の点を伸ばすイージング (`ProgressAnimationSpec`)
pub const LINEAR_HANDOFF_EASING: CubicBezier = EASING_LINEAR_CUBIC_BEZIER;

/// 円が不確定から決定的へ切り替わるときの、弧と回転を決定的な形へつなぐ時間の最小値と最大値。
/// 残りの回転の割合で間を取る (`MinHandoffDurationMillis`、`MaxHandoffDurationMillis`)
pub const CIRCULAR_HANDOFF_DURATION: (Duration, Duration) = (DURATION_MEDIUM2, DURATION_LONG4);

/// 円が不確定から決定的へ切り替わるときの、弧と回転を決定的な形へつなぐイージング
/// (`CircularWavyProgressNode.startIndeterminateAnimation`)
pub const CIRCULAR_HANDOFF_EASING: CubicBezier = EASING_EMPHASIZED_DECELERATE_CUBIC_BEZIER;
