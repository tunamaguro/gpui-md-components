// Ported from Material Web (https://github.com/material-components/material-web)
// Source: tokens/versions/latest/sass/_md-comp-sheet-side.scss @ de5470f7ed6a653457ca8f5cc0e7f7602c7a8391
// Copyright 2026 Google LLC. Licensed under the Apache License, Version 2.0.

//! サイドシートのトークン
//!
//! Compose はサイドシートの部品とトークンを持たないため、Material Web の生成トークンから転記している

use crate::Dp;
use crate::elevation::Elevation;
use crate::shape::ShapeKey;
use md3_color::ColorRole;

/// `docked-container-width`
pub const DOCKED_CONTAINER_WIDTH: Dp = Dp(256.0);
/// `docked-standard-container-color`
pub const DOCKED_STANDARD_CONTAINER_COLOR: ColorRole = ColorRole::Surface;
/// `docked-standard-container-elevation`
pub const DOCKED_STANDARD_CONTAINER_ELEVATION: Elevation = Elevation::Level0;
/// `docked-modal-container-color`
pub const DOCKED_MODAL_CONTAINER_COLOR: ColorRole = ColorRole::SurfaceContainerLow;
/// `docked-modal-container-elevation`
pub const DOCKED_MODAL_CONTAINER_ELEVATION: Elevation = Elevation::Level1;
/// `docked-modal-container-shape`
pub const DOCKED_MODAL_CONTAINER_SHAPE: ShapeKey = ShapeKey::CornerLargeStart;
/// `docked-divider-color`
pub const DOCKED_DIVIDER_COLOR: ColorRole = ColorRole::Outline;
/// `docked-headline-color`
pub const DOCKED_HEADLINE_COLOR: ColorRole = ColorRole::OnSurfaceVariant;
