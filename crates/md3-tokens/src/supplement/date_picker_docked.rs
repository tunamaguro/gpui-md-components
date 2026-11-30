// Ported from Material Web (https://github.com/material-components/material-web)
// Source: tokens/versions/latest/sass/_md-comp-date-picker-docked.scss
//         (Google Material 3 34.0.21) @ de5470f7ed6a653457ca8f5cc0e7f7602c7a8391
// Copyright 2026 Google LLC. Licensed under the Apache License, Version 2.0.

//! 欄の下に開くデイトピッカー (Docked) の値。Compose にはトークンが無いため、Material Web のトークンから転記している
//!
//! 日付のセルと文字の色・書体はモーダルのデイトピッカーと同じ値なので、
//! [`crate::component::date_picker_modal`] を使う

use crate::Dp;
use crate::elevation::Elevation;
use crate::shape::ShapeKey;
use crate::typography::TypeScale;
use md3_color::ColorRole;

/// 容器の高さ (`container-height`)
pub const CONTAINER_HEIGHT: Dp = Dp(456.0);
/// 容器の幅 (`container-width`)
pub const CONTAINER_WIDTH: Dp = Dp(360.0);
/// 容器の色 (`container-color`)
pub const CONTAINER_COLOR: ColorRole = ColorRole::SurfaceContainerHigh;
/// 容器の影の高さ (`container-elevation`)
pub const CONTAINER_ELEVATION: Elevation = Elevation::Level3;
/// 容器の形 (`container-shape`)
pub const CONTAINER_SHAPE: ShapeKey = ShapeKey::CornerLarge;
/// 月と年を選ぶボタンを並べた見出しの高さ (`header-height`)
pub const HEADER_HEIGHT: Dp = Dp(64.0);
/// 月と年を選ぶボタンの高さ (`menu-button-container-height`)
pub const MENU_BUTTON_CONTAINER_HEIGHT: Dp = Dp(40.0);
/// 月と年を選ぶボタンの形 (`menu-button-container-shape`)
pub const MENU_BUTTON_CONTAINER_SHAPE: ShapeKey = ShapeKey::CornerFull;
/// 月と年を選ぶボタンのアイコンの大きさ (`menu-button-icon-size`)
pub const MENU_BUTTON_ICON_SIZE: Dp = Dp(18.0);
/// 月と年を選ぶボタンの文字と矢印の色 (`menu-button-label-text-color`、`menu-button-icon-color`)
pub const MENU_BUTTON_CONTENT_COLOR: ColorRole = ColorRole::OnSurfaceVariant;
/// 無効な月と年を選ぶボタンの矢印の色 (`menu-button-disabled-icon-color`)
pub const MENU_BUTTON_DISABLED_ICON_COLOR: ColorRole = ColorRole::OnSurface;
/// 無効な月と年を選ぶボタンの矢印の不透明度 (`menu-button-disabled-icon-opacity`)
pub const MENU_BUTTON_DISABLED_ICON_OPACITY: f32 = 0.38;
/// 月と年を選ぶボタンの書体 (`menu-button-label-text-font`)
pub const MENU_BUTTON_LABEL_TEXT_FONT: TypeScale = TypeScale::LabelLarge;
/// 月と年の一覧の項目の高さ (`menu-list-item-container-height`)
pub const MENU_LIST_ITEM_CONTAINER_HEIGHT: Dp = Dp(48.0);
/// 月と年の一覧の項目の文字の色と状態レイヤーの色 (`menu-list-item-label-text-color`、`menu-list-item-*-state-layer-color`)
pub const MENU_LIST_ITEM_LABEL_TEXT_COLOR: ColorRole = ColorRole::OnSurface;
/// 月と年の一覧の項目の書体 (`menu-list-item-label-text-font`)
pub const MENU_LIST_ITEM_LABEL_TEXT_FONT: TypeScale = TypeScale::BodyLarge;
/// 選ばれている項目の容器の色 (`menu-list-item-selected-container-color`)
pub const MENU_LIST_ITEM_SELECTED_CONTAINER_COLOR: ColorRole = ColorRole::SurfaceVariant;
/// 選ばれている項目の先頭のチェックの大きさ (`menu-list-item-selected-leading-icon-size`)
pub const MENU_LIST_ITEM_SELECTED_LEADING_ICON_SIZE: Dp = Dp(24.0);
/// 選ばれている項目の先頭のチェックの色 (`menu-list-item-selected-leading-icon-color`)
pub const MENU_LIST_ITEM_SELECTED_LEADING_ICON_COLOR: ColorRole = ColorRole::OnSurface;
