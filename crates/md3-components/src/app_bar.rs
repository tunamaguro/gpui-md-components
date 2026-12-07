// 配置・余白・タイトルの置き方は Jetpack Compose Material 3 から移植している
// (https://android.googlesource.com/platform/frameworks/support)
// Source: compose/material3/material3/src/commonMain/kotlin/androidx/compose/material3/AppBar.kt
//         (`TopAppBar`、`CenterAlignedTopAppBar`、`MediumFlexibleTopAppBar`、`LargeFlexibleTopAppBar`、
//         `SingleRowTopAppBar`、`TwoRowsTopAppBar`、`TopAppBarLayout`、`TopAppBarMeasurePolicy`、`TopAppBarDefaults`)
//         @ 2a941dd11aabd9bb7d2016ed159764b220117c20
// Copyright 2021 The Android Open Source Project. Licensed under the Apache License, Version 2.0.
// トークンの値と版は md3-tokens の各ファイルにある

//! MD3 のトップアプリバー

use web_time::Instant;

use gpui::{
    AnimationExt, AnyElement, App, Div, ElementId, Hsla, InteractiveElement, IntoElement,
    ParentElement, Pixels, Refineable, RenderOnce, ScrollHandle, SharedString, SpringAnimation,
    SpringState, StyleRefinement, Styled, Window, canvas, div, point, prelude::FluentBuilder, px,
};
use gpui_headless::scroll_area::ScrollArea;
use md3_theme::md3_tokens::component::{
    app_bar, app_bar_large_flexible, app_bar_medium_flexible, app_bar_small,
};
use md3_theme::md3_tokens::focus_ring;
use md3_theme::md3_tokens::motion::MotionSchemeKey;
use md3_theme::md3_tokens::supplement::app_bar as supplement;
use md3_theme::md3_tokens::typography::TypeScale;
use md3_theme::{SharedTheme, Theme, ThemeExt, dp, easing};

use crate::{IconButton, util};

/// トップアプリバーの大きさ
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TopAppBarVariant {
    /// ナビゲーションのアイコン・タイトル・操作を高さ 64dp の 1 行に並べる
    #[default]
    Small,
    /// ナビゲーションのアイコンと操作の行の下に、大きなタイトルの行を置く
    Medium,
    /// Medium よりさらに大きなタイトルの行を置く
    Large,
}

/// タイトルの横の位置
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TopAppBarTitleAlignment {
    /// 左端に寄せる
    #[default]
    Start,
    /// バーの幅の中央に置く。ナビゲーションのアイコンや操作に重なる場合は、重ならない位置までずらす
    Center,
}

/// MD3 のトップアプリバー
///
/// 画面の上端に、ナビゲーションのアイコン・タイトル・操作を並べる。子の要素は操作として右端に並べる。
/// 操作には主に [`IconButton`] を置く。全画面のダイアログの確定するボタンのような Text button も置ける。
/// ナビゲーションのアイコンと操作は、それぞれ幅と高さ 48dp 以上の枠の中央に置く。
/// バーは置いた場所の幅に広がる。タイトルと補足の文は、Small では 1 行に収まらない部分を省略し、
/// Medium と Large では折り返す。
///
/// タイトルと補足の文は支援技術にテキストとして公開される。
/// Tab で到達できるナビゲーションのアイコンと操作は、この順に並ぶ
#[derive(IntoElement)]
pub struct TopAppBar {
    id: ElementId,
    title: SharedString,
    subtitle: Option<SharedString>,
    variant: TopAppBarVariant,
    alignment: TopAppBarTitleAlignment,
    navigation_icon: Option<IconButton>,
    actions: Vec<AnyElement>,
    scrolled: bool,
    /// [`TopAppBarScaffold`] が折りたたむときの、下の行を折りたたんだ割合。`Some` なら上の行だけを描く
    collapsed: Option<f32>,
    style: StyleRefinement,
    theme: Option<SharedTheme>,
}

impl TopAppBar {
    /// `title` をタイトルにしたバーを作る
    ///
    /// `id` は同じ親の中で一意にし、描画のたびに同じ値を渡すこと
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            subtitle: None,
            variant: TopAppBarVariant::default(),
            alignment: TopAppBarTitleAlignment::default(),
            navigation_icon: None,
            actions: Vec::new(),
            scrolled: false,
            collapsed: None,
            style: StyleRefinement::default(),
            theme: None,
        }
    }

    /// タイトルの下に `subtitle` を補足の文として置く
    ///
    /// Medium と Large では、補足の文の分だけバーが高くなる
    pub fn subtitle(mut self, subtitle: impl Into<SharedString>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }

    /// バーの下に内容がスクロールして入り込んでいるかを設定する
    ///
    /// `true` のあいだ、容器をスクロール中の色で塗る。既定は `false`。値が変わると色をバネで変え、
    /// モーションを減らす設定 ([`App::reduce_motion`]) ではすぐに変える。
    /// [`Styled`] で背景を指定した場合は、どちらの状態でもその背景で塗る。
    /// バーの高さはスクロールで変わらない
    pub fn scrolled(mut self, scrolled: bool) -> Self {
        self.scrolled = scrolled;
        self
    }

    /// バーの大きさを設定する
    pub fn variant(mut self, variant: TopAppBarVariant) -> Self {
        self.variant = variant;
        self
    }

    /// タイトルの横の位置を設定する
    pub fn title_alignment(mut self, alignment: TopAppBarTitleAlignment) -> Self {
        self.alignment = alignment;
        self
    }

    /// 左端に `icon` をナビゲーションのアイコンとして置く
    ///
    /// 有効な `icon` は、[`IconButton::colors`] でアイコンの色を指定すれば、どのバリアントでもその色で描く。
    /// 指定しなければ、Standard と Outlined はナビゲーションのアイコンの色で、Filled と FilledTonal はバリアントの色で描く。
    /// 無効な `icon` は [`IconButton`] の無効時の色で描く
    pub fn navigation_icon(mut self, icon: IconButton) -> Self {
        self.navigation_icon = Some(icon);
        self
    }

    /// アプリ全体のテーマ ([`ThemeExt::md3_theme`]) の代わりに `theme` で描く
    ///
    /// ナビゲーションのアイコンは、[`IconButton::theme`] でテーマを指定していなければこのテーマで描く。
    /// 操作として置いた子の要素には渡らないため、子の要素ごとに指定すること
    pub fn theme(mut self, theme: SharedTheme) -> Self {
        self.theme = Some(theme);
        self
    }
}

/// `scale` の書体で `text` を描いたときの、最後の行の基準線から行の下端までの距離
///
/// gpui は行の高さの中で文字の上下の余白を等しくして基準線を置く
fn descent_below_baseline(
    theme: &Theme,
    scale: TypeScale,
    text: &SharedString,
    window: &Window,
) -> Pixels {
    let mut style = window.text_style();
    style.refine(&theme.text_style(scale));
    let font_size = style.font_size.to_pixels(window.rem_size());
    let line_height = style.line_height_in_pixels(window.rem_size());
    // shape_line は改行を含む文字列を受け付けないため、最後の行だけを測る
    let last: SharedString = text.lines().last().unwrap_or_default().to_owned().into();
    let line =
        window
            .text_system()
            .shape_line(last.clone(), font_size, &[style.to_run(last.len())], None);
    line_height - ((line_height - line.ascent - line.descent) / 2.0 + line.ascent)
}

/// 行の左端の箱。ナビゲーションのアイコンが無くてもタイトルの前に `TITLE_INSET` を空ける
fn leading_box() -> Div {
    div()
        .flex()
        .items_center()
        .flex_none()
        .min_w(dp(supplement::TITLE_INSET))
}

/// 行の右端の、操作を並べる箱
fn trailing_box() -> Div {
    div()
        .flex()
        .items_center()
        .flex_none()
        .gap(dp(app_bar::ICON_BUTTON_SPACE))
        .pr(dp(app_bar::TRAILING_SPACE))
}

/// タイトルと両端を 1 行に並べる。中央に置くときは、両端を同じ割合で伸ばしてタイトルを行の中央に置く。
/// 両端は中身より狭くならないため、タイトルが中身に重なる場合は重ならない位置までずれる
fn title_row(centered: bool, leading: Div, title: Option<Div>, trailing: Div) -> Div {
    let row = div().flex().items_center().w_full();
    if centered {
        row.child(div().flex().flex_1().flex_basis(px(0.0)).child(leading))
            .children(title.map(|title| title.flex_shrink(1.0)))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .flex_basis(px(0.0))
                    .justify_end()
                    .child(trailing),
            )
    } else {
        row.child(leading)
            .child(div().flex_1().min_w_0().flex().children(title))
            .child(trailing)
    }
}

/// タイトルと補足の文を縦に並べた要素。`single_line` なら 1 行に収め、そうでなければ折り返す。
/// `exposed` が偽なら、文字を支援技術に公開しない
fn title_block(
    theme: &Theme,
    (title_font, subtitle_font): (TypeScale, TypeScale),
    single_line: bool,
    centered: bool,
    exposed: bool,
    title: SharedString,
    subtitle: Option<SharedString>,
) -> Div {
    let small = single_line;
    // 1 行に収める。truncate は幅による折り返しだけを止めるため、改行も空白にする
    let one_line = |content: SharedString| -> SharedString {
        if small && content.contains('\n') {
            content.replace('\n', " ").into()
        } else {
            content
        }
    };
    let text = |font: TypeScale, color: Hsla, content: AnyElement| {
        let mut element = div().text_color(color);
        element.text_style().refine(&theme.text_style(font));
        element
            .when(small, |this| this.truncate())
            .when(centered, |this| this.text_center())
            .child(content)
    };
    div()
        .debug_selector(|| "md3-app-bar-title".into())
        .flex()
        .flex_col()
        .min_w_0()
        .px(dp(app_bar::LEADING_SPACE))
        .when(centered, |this| this.items_center())
        // 文字列の ID は呼び出し位置から作られ、利用者が子の要素に付ける ID とぶつからない
        // 文字列をそのまま子にすると支援技術に公開されない
        .child(text(
            title_font,
            theme.color(app_bar::TITLE_COLOR),
            if exposed {
                gpui::text!(one_line(title)).into_any_element()
            } else {
                one_line(title).into_any_element()
            },
        ))
        .when_some(subtitle, |this, subtitle| {
            this.child(text(
                subtitle_font,
                theme.color(app_bar::SUBTITLE_COLOR),
                if exposed {
                    gpui::text!(one_line(subtitle)).into_any_element()
                } else {
                    one_line(subtitle).into_any_element()
                },
            ))
        })
}

/// 大きさごとのタイトルと補足の文の書体
fn fonts(variant: TopAppBarVariant) -> (TypeScale, TypeScale) {
    match variant {
        TopAppBarVariant::Small => (app_bar_small::TITLE_FONT, app_bar_small::SUBTITLE_FONT),
        TopAppBarVariant::Medium => (
            app_bar_medium_flexible::TITLE_FONT,
            app_bar_medium_flexible::SUBTITLE_FONT,
        ),
        TopAppBarVariant::Large => (
            app_bar_large_flexible::TITLE_FONT,
            app_bar_large_flexible::SUBTITLE_FONT,
        ),
    }
}

/// Medium と Large の、大きなタイトルを置く下の行。タイトルを不透明度 `title_opacity` で描き、
/// 不透明度が 0.5 より大きい間だけ支援技術に公開する
fn expanded_title_row(
    theme: &Theme,
    variant: TopAppBarVariant,
    centered: bool,
    title_opacity: f32,
    title: SharedString,
    subtitle: Option<SharedString>,
    window: &Window,
) -> Div {
    let (title_font, subtitle_font) = fonts(variant);
    let (expanded_height, bottom_padding) = match variant {
        TopAppBarVariant::Medium => (
            if subtitle.is_some() {
                app_bar_medium_flexible::LARGE_CONTAINER_HEIGHT
            } else {
                app_bar_medium_flexible::CONTAINER_HEIGHT
            },
            supplement::MEDIUM_TITLE_BOTTOM_PADDING,
        ),
        _ => (
            if subtitle.is_some() {
                app_bar_large_flexible::LARGE_CONTAINER_HEIGHT
            } else {
                app_bar_large_flexible::CONTAINER_HEIGHT
            },
            supplement::LARGE_TITLE_BOTTOM_PADDING,
        ),
    };
    // 下の行は、タイトルの最後の行 (補足の文があればその行) の基準線を下端から決まった距離に置く。
    // 行はタイトルが収まる高さまで伸びる。タイトルの下の余白は行の高さに収まらなければ縮める
    let (last_font, last_text) = match &subtitle {
        Some(subtitle) => (subtitle_font, subtitle),
        None => (title_font, &title),
    };
    let gap = (dp(bottom_padding) - descent_below_baseline(theme, last_font, last_text, window))
        .max(px(0.0));
    // 余白は高さ 0 から伸びるため、行の高さはタイトルの高さと行の最小の高さの大きいほうになる。
    // 余った高さは余白が `gap` まで受け取り、残りはタイトルの上に空ける
    div()
        .flex()
        .flex_col()
        .justify_end()
        .min_h(dp(expanded_height) - dp(app_bar_small::CONTAINER_HEIGHT))
        .child(title_row(
            centered,
            leading_box(),
            Some(
                title_block(
                    theme,
                    fonts(variant),
                    false,
                    centered,
                    title_opacity > 0.5,
                    title,
                    subtitle,
                )
                .opacity(title_opacity),
            ),
            trailing_box(),
        ))
        .child(div().flex_grow_1().flex_basis(px(0.0)).max_h(gap))
}

impl RenderOnce for TopAppBar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = self.theme.unwrap_or_else(|| cx.md3_theme().clone());
        let edge = dp(app_bar::LEADING_SPACE);
        let centered = self.alignment == TopAppBarTitleAlignment::Center;

        // Compose のアイコンボタンと同じ間隔で並べるため、アイコンボタンを 48dp 四方の配置枠の中央に置く。
        // 押せる範囲はアイコンボタン自身の大きさのまま
        let target = |element: AnyElement| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .min_w(dp(supplement::ICON_TARGET_SIZE))
                .min_h(dp(supplement::ICON_TARGET_SIZE))
                .child(element)
        };
        let leading = |navigation: Option<IconButton>| {
            leading_box().when_some(navigation, |this, icon| {
                this.pl(edge).child(target(
                    icon.default_content(app_bar::LEADING_ICON_COLOR)
                        .default_theme(theme.clone())
                        .into_any_element(),
                ))
            })
        };
        let trailing =
            |actions: Vec<AnyElement>| trailing_box().children(actions.into_iter().map(target));

        let collapsed_height = dp(app_bar_small::CONTAINER_HEIGHT);
        let container = theme.color(app_bar::CONTAINER_COLOR);
        let scrolled_container = theme.color(app_bar::ON_SCROLL_CONTAINER_COLOR);

        if let Some(fraction) = self
            .collapsed
            .filter(|_| self.variant != TopAppBarVariant::Small)
        {
            // 上の行だけを描く。下の行は TopAppBarScaffold が内容の先頭か、バーの下に置く。
            // Compose の `TwoRowsTopAppBar` と同じく、上の行に Small の書体のタイトルを置いて折りたたんだ割合で
            // 現し、半分以上折りたたむと下の行の代わりに支援技術に公開する。
            // 途中の色は Compose の Oklab ではなく、sRGB で重ねて求める
            let title = title_block(
                &theme,
                fonts(TopAppBarVariant::Small),
                true,
                centered,
                fraction >= 0.5,
                self.title,
                self.subtitle,
            )
            .opacity(easing(supplement::TOP_TITLE_ALPHA_EASING)(fraction));
            let color_fraction =
                easing(supplement::CONTAINER_COLOR_EASING)(fraction).clamp(0.0, 1.0);
            // 中の要素の id を折りたたまないバーと揃え、振る舞いを切り替えても状態を保つ
            let mut bar = div()
                .id("container")
                .w_full()
                .flex()
                .flex_col()
                .bg(container.blend(scrolled_container.opacity(color_fraction)))
                .child(
                    title_row(
                        centered,
                        leading(self.navigation_icon),
                        Some(title),
                        trailing(self.actions),
                    )
                    .h(collapsed_height),
                );
            bar.style().refine(&self.style);
            return div().id(self.id).w_full().child(bar).into_any_element();
        }

        // バネの要素がバーの id を持つため、中の要素には固定の id を付ける。
        // 利用者が Styled でスクロールを指定したときの状態は、この id の下に保たれる
        let bar = div().id("container").w_full().flex().flex_col();
        let bar = match self.variant {
            TopAppBarVariant::Small => bar.child(
                title_row(
                    centered,
                    leading(self.navigation_icon),
                    Some(title_block(
                        &theme,
                        fonts(self.variant),
                        true,
                        centered,
                        true,
                        self.title,
                        self.subtitle,
                    )),
                    trailing(self.actions),
                )
                .min_h(collapsed_height),
            ),
            TopAppBarVariant::Medium | TopAppBarVariant::Large => bar
                .child(
                    title_row(
                        centered,
                        leading(self.navigation_icon),
                        None,
                        trailing(self.actions),
                    )
                    .h(collapsed_height),
                )
                .child(expanded_title_row(
                    &theme,
                    self.variant,
                    centered,
                    1.,
                    self.title,
                    self.subtitle,
                    window,
                )),
        };
        // 目標の色とバネは Compose の `SingleRowTopAppBar` に合わせ、内容が入り込むと目標を切り替えて
        // DefaultEffects のバネで変える。高さを変えないため、Medium と Large にも同じ切り替えを使う。
        // 途中の色は Compose の Oklab ではなく、sRGB で重ねて求める
        let style = self.style;
        // バネの状態は id ごとに保たれるため、バーの id をそのまま使い、子の id もその下に置く
        bar.with_spring(
            self.id,
            SpringAnimation::new(theme.spring(MotionSchemeKey::DefaultEffects)).to(self.scrolled),
            move |mut this, phase| {
                this =
                    this.bg(container.blend(scrolled_container.opacity(phase.0.clamp(0.0, 1.0))));
                this.style().refine(&style);
                this
            },
        )
        .into_any_element()
    }
}

impl Styled for TopAppBar {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl ParentElement for TopAppBar {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.actions.extend(elements);
    }
}

/// 端へ寄せるバネが止まったとみなす、位置の差 (px)
const SNAP_EPSILON: f32 = 0.5;
/// 端へ寄せている間に、最後に反映した値からこれより離れたら、ほかの入力で動いたとみなして寄せるのをやめる (px)
const SNAP_CANCEL_DISTANCE: f32 = 0.5;

/// 入力が終わった後に、隠す量か内容のスクロールの位置を端へ寄せるバネ
#[derive(Clone)]
struct Snap {
    state: SpringState,
    target: f32,
    /// バネを最後に進めた時刻
    last: Instant,
    /// 最後に反映した値。反映した後に値が変わっていたら、寄せるのをやめる
    applied: f32,
}

/// [`TopAppBarScaffold`] で内容をスクロールしたときのバーの振る舞い
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TopAppBarScrollBehavior {
    /// バーの高さを変えない。Small のバーは、内容がバーの下に入り込んでいる間はスクロール中の色で塗る。
    /// Medium と Large のバーは色を変えない (Compose の `pinnedScrollBehavior` と同じ)
    #[default]
    Pinned,
    /// Medium と Large のバーで、内容を下へスクロールすると、大きなタイトルの行を内容と一緒にスクロールして
    /// 上の行の高さまで折りたたむ。折りたたむにつれて、上の行に小さなタイトルと補足の文を表示し、
    /// バーをスクロール中の色に変える。内容を先頭まで戻すと元の高さに戻る。
    /// 内容が短くても折りたためるよう、内容の末尾に、内容の領域の高さに足りない分の余白を空ける。
    /// 内容の領域の上のホイール・トラックパッド・タッチのパンの入力が 150 ms 途切れたときに折りたたむ途中なら、
    /// 半分未満なら元の高さへ、半分以上なら折りたたんだ高さへ、内容を DefaultEffects のバネでスクロールする
    /// (Compose の既定のスナップ。フリングは無い)。
    /// 指を離していなくても、指を置いたまま 150 ms 止めると寄せる。寄せている間に内容が動くと寄せるのをやめる。
    /// Small のバーでは [`TopAppBarScrollBehavior::Pinned`] と同じ
    ExitUntilCollapsed,
    /// 内容の領域の上でホイール・トラックパッド・タッチのパン (指を離した後の慣性を含む) で内容を下へ送ると
    /// バーを上へ動かして隠し、上へ戻すとどの位置からでもすぐに現す
    /// (Compose の `enterAlwaysScrollBehavior`)。バーが動いた入力では、内容をスクロールしない。
    /// 横の量が縦の量以上の入力ではバーを動かさない。
    /// Small のバーはバー全体を隠し、内容がバーの下に入り込んでいる間はスクロール中の色で塗る。
    /// Medium と Large のバーは大きなタイトルの行だけを隠し、隠すにつれて上の行に小さなタイトルと補足の文を表示し、
    /// バーをスクロール中の色に変える。
    /// キーやフォーカスの移動によるスクロールではバーを動かさない。キーボードでフォーカスを内容の領域の外へ移すと
    /// (隠したバーの中の操作へ Tab で移った場合を含む)、移った次の描画で 1 度だけバーを現す。
    /// Small のバーは、キーボードでフォーカスを内容の領域の外へ移した後、次にフォーカスが移るまで隠さない
    /// (隠す向きの入力は内容に届く)。
    /// 内容が収まっている間は、内容の中の要素へ移った場合も内容の領域の外として扱うことがある
    /// (現し、フォーカスがある間は隠さない)。
    /// クリックでバーの中の操作にフォーカスを移した後にバーを隠すと、フォーカスは見えない操作に残り、キーで実行できる
    /// (Compose と同じ)。
    /// バーが現れて内容の領域が下へ動き、入力の位置がバーの上になると、以降の入力ではバーを動かさない
    /// (Compose のホイールと同じ。タッチのパンは Compose と異なり、パンの途中でもそこで止まる)。
    /// 内容の領域の上のホイール・トラックパッド・タッチのパンの入力が 150 ms 途切れたときに隠す途中なら、
    /// 半分未満なら現した位置へ、半分以上なら隠した位置へ、DefaultEffects のバネで寄せる
    /// (Compose の既定のスナップ。フリングは無い)。
    /// 指を離していなくても、指を置いたまま 150 ms 止めると寄せる。寄せている間にバーが動くと寄せるのをやめる
    EnterAlways,
}

/// MD3 のトップアプリバーと、その下で縦にスクロールする内容
///
/// 置いた場所の大きさいっぱいに、上端にバーを、その下に子の要素を縦に並べた内容の領域を置く。
/// 内容が収まらない場合は、内容の領域が縦にスクロールする。
/// バーは [`TopAppBarScaffold::scroll_behavior`] に従って変わる。
/// バーの色は振る舞いに応じて内容のスクロールの位置やバーを隠した量から決めるため、
/// [`TopAppBar::scrolled`] に渡した値は使わない
///
/// - 内容の中の要素にフォーカスが移ると、その要素が表示範囲に収まるよう内容をスクロールする。対象は
///   `gpui_headless::scroll_area::RevealOnFocus::reveal_on_focus` を付けた要素か
///   `scroll_into_view_on_focus` を子に置いた要素で、内容との間に `gpui::deferred` で遅らせて描く要素が無いもの
/// - 内容が収まらない間は、内容の領域が Tab で到達できる要素になり、フォーカス中は上下の矢印キー・Page Up・Page Down・
///   Home・End でスクロールする。キーボードでフォーカスした間は、領域の内側にフォーカスリングを描く
/// - 折りたたむ振る舞いでも、バーのタイトルと補足の文は支援技術に 1 度だけ公開される。
///   半分以上折りたたむと、上の行の小さなタイトルを公開する
///
/// 支援技術には、内容の領域がバーのタイトルを名前とするスクロールの領域として公開される。
/// バーに [`Styled`] で付けたスタイルは、バーの本体 (Medium と Large を折りたたむ振る舞いでは上の行) に適用する。
/// [`TopAppBarScrollBehavior::EnterAlways`] の Small のバーでは、隠すときにスタイルごと動き、
/// 隠していない間もバーの外へはみ出す部分 (影など) は切り取られる。背景は、
/// [`TopAppBarScrollBehavior::ExitUntilCollapsed`] と [`TopAppBarScrollBehavior::EnterAlways`] で
/// 折りたたむ大きなタイトルの行にも適用する。
/// この要素に [`Styled`] で付けたスタイルは、バーと内容の領域を包む要素に適用する
#[derive(IntoElement)]
pub struct TopAppBarScaffold {
    id: ElementId,
    bar: TopAppBar,
    behavior: TopAppBarScrollBehavior,
    children: Vec<AnyElement>,
    style: StyleRefinement,
}

impl TopAppBarScaffold {
    /// `bar` をバーにした、内容の領域を持つ要素を作る
    ///
    /// `id` は同じ親の中で一意にし、描画のたびに同じ値を渡すこと。内容のスクロールの位置は `id` ごとに保たれる
    pub fn new(id: impl Into<ElementId>, bar: TopAppBar) -> Self {
        Self {
            id: id.into(),
            bar,
            behavior: TopAppBarScrollBehavior::default(),
            children: Vec::new(),
            style: StyleRefinement::default(),
        }
    }

    /// 内容をスクロールしたときのバーの振る舞いを設定する。既定は [`TopAppBarScrollBehavior::Pinned`]
    pub fn scroll_behavior(mut self, behavior: TopAppBarScrollBehavior) -> Self {
        self.behavior = behavior;
        self
    }
}

impl ParentElement for TopAppBarScaffold {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl Styled for TopAppBarScaffold {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for TopAppBarScaffold {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = self
            .bar
            .theme
            .clone()
            .unwrap_or_else(|| cx.md3_theme().clone());
        let (scroll, row_height, bar_height, hidden_state) =
            window.with_element_namespace(self.id.clone(), |window| {
                (
                    window
                        .use_keyed_state("scroll", cx, |_, _| ScrollHandle::new())
                        .read(cx)
                        .clone(),
                    // 前の描画で測った、大きなタイトルの行の高さ
                    window.use_keyed_state("expanded-row", cx, |_, _| None::<Pixels>),
                    // 前の描画で測った、隠していないときのバーの高さ
                    window.use_keyed_state("bar-height", cx, |_, _| None::<Pixels>),
                    // EnterAlways でバーを隠している量
                    window.use_keyed_state("hidden", cx, |_, _| 0f32),
                )
            });
        let content_focus =
            util::keyed_focus_handle(&(self.id.clone(), "content").into(), window, cx);
        let content_focus_visible = gpui_headless::is_focus_visible(&content_focus, window, cx);
        let two_rows = self.bar.variant != TopAppBarVariant::Small;
        let collapsing = self.behavior == TopAppBarScrollBehavior::ExitUntilCollapsed && two_rows;
        let enter_always = self.behavior == TopAppBarScrollBehavior::EnterAlways;
        // 内容の要素はスクロールの範囲を超えた位置を prepaint で戻すため、直前の prepaint で記録した最大量で抑える
        let content_offset = {
            let scroll = scroll.clone();
            move || (-scroll.offset().y.max(-scroll.max_offset().y)).max(px(0.)) / px(1.)
        };
        // 入力が終わった後に端へ寄せている途中なら、バネを進める。
        // ExitUntilCollapsed は内容のスクロールの位置、EnterAlways は隠す量を動かす
        let snap_state = window.use_keyed_state((self.id.clone(), "snap"), cx, |_, _| None::<Snap>);
        if let Some(snap) = snap_state.read(cx).clone() {
            let current = if enter_always {
                *hidden_state.read(cx)
            } else {
                content_offset()
            };
            // 寄せている間に入力などで動いたら、寄せるのをやめる。振る舞いを切り替えたときもやめる
            let moved = (current - snap.applied).abs() > SNAP_CANCEL_DISTANCE;
            let next = if moved || !(collapsing || enter_always) {
                None
            } else {
                let config = theme.spring(MotionSchemeKey::DefaultEffects);
                let now = cx.background_executor().now();
                let state = config.step(snap.state, snap.target, (now - snap.last).as_secs_f32());
                let settled =
                    cx.reduce_motion() || config.is_settled(state, snap.target, SNAP_EPSILON);
                let value = if settled { snap.target } else { state.position };
                if enter_always {
                    hidden_state.update(cx, |hidden, _| *hidden = value);
                } else {
                    scroll.set_offset(point(scroll.offset().x, px(-value)));
                }
                (!settled).then_some(Snap {
                    state,
                    last: now,
                    applied: value,
                    ..snap
                })
            };
            if next.is_some() {
                window.request_animation_frame();
            }
            snap_state.update(cx, |snap, _| *snap = next);
        }
        let offset = px(content_offset());
        // 直前の prepaint で記録した内容の領域の高さ。変わったときは下の行で測って描き直す
        let viewport = scroll.bounds().size.height;
        let label = self.bar.title.clone();
        // EnterAlways で隠せる高さ。2 行のバーは大きなタイトルの行、1 行のバーはバー全体
        let hide_limit = match (enter_always, two_rows) {
            (false, _) => 0.,
            (true, true) => row_height.read(cx).map_or(0., |height| height / px(1.)),
            (true, false) => bar_height.read(cx).map_or(0., |height| height / px(1.)),
        };
        // キーボードで移したフォーカスと、移った先が内容の領域の中かを確かめたか。次にフォーカスが移るまで保つ
        let keyboard_focus =
            window.use_keyed_state((self.id.clone(), "keyboard-focus"), cx, |_, _| None::<bool>);
        if gpui_headless::focus_moved((self.id.clone(), "focus"), window, cx) {
            let keyboard = window
                .focused(cx)
                .is_some_and(|focused| gpui_headless::is_focus_visible(&focused, window, cx));
            keyboard_focus.update(cx, |state, _| *state = keyboard.then_some(false));
            if keyboard {
                window.request_animation_frame();
            }
        } else if *keyboard_focus.read(cx) == Some(false) {
            // 要素の親子関係は直前に描いたフレームから判定するため、移った描画では、同じ更新で足した要素が
            // 内容の領域の中かを判定できない。次の描画で確かめ、外なら 1 度だけバーを現す
            keyboard_focus.update(cx, |state, _| *state = Some(true));
            if enter_always && !content_focus.contains_focused(window, cx) {
                hidden_state.update(cx, |hidden, _| *hidden = 0.);
            }
        }
        let keyboard_outside =
            *keyboard_focus.read(cx) == Some(true) && !content_focus.contains_focused(window, cx);
        // EnterAlways 以外では隠さない。振る舞いを切り替えて戻したときに、前に隠した量から始めない。
        // バーの高さが変わったら、隠した量を測り直した上限に収める
        let hidden = if enter_always {
            hidden_state.read(cx).clamp(0., hide_limit)
        } else {
            0.
        };
        if *hidden_state.read(cx) != hidden {
            hidden_state.update(cx, |stored, _| *stored = hidden);
        }
        let natural_row = *row_height.read(cx);
        let natural_bar = *bar_height.read(cx);
        // 端へ寄せ始めるときに、その時点で測った高さを読む
        let measured = (row_height.clone(), bar_height.clone());
        let (bar, expanded_row) = if collapsing || (enter_always && two_rows) {
            // ExitUntilCollapsed は大きなタイトルの行を内容と一緒にスクロールし、EnterAlways はバーの中で隠し、
            // 隠れた割合を折りたたんだ割合にする (`collapsedFraction`)
            let fraction = if collapsing {
                row_height
                    .read(cx)
                    .filter(|height| *height / px(1.) > 0.)
                    .map_or(0., |height| (offset / height).min(1.))
            } else if hide_limit > 0. {
                hidden / hide_limit
            } else {
                0.
            };
            let container = theme.color(app_bar::CONTAINER_COLOR);
            let scrolled_container = theme.color(app_bar::ON_SCROLL_CONTAINER_COLOR);
            let measure = canvas(
                {
                    let scroll = scroll.clone();
                    move |bounds, window, cx| {
                        let height = Some(bounds.size.height);
                        if *row_height.read(cx) != height {
                            row_height.update(cx, |row_height, _| *row_height = height);
                            window.request_animation_frame();
                        }
                        // 内容の末尾の余白は内容の領域の高さから決めるため、高さが変わったら描き直す
                        if scroll.bounds().size.height != viewport {
                            window.request_animation_frame();
                        }
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .size_full();
            let color_fraction =
                easing(supplement::CONTAINER_COLOR_EASING)(fraction).clamp(0.0, 1.0);
            // 下の行のタイトルは Compose と同じく 1 - 割合で消え、上の行のタイトルを公開する間は公開しない
            let mut row = expanded_title_row(
                &theme,
                self.bar.variant,
                self.bar.alignment == TopAppBarTitleAlignment::Center,
                1. - fraction,
                self.bar.title.clone(),
                self.bar.subtitle.clone(),
                window,
            )
            .relative()
            .flex_none()
            .bg(container.blend(scrolled_container.opacity(color_fraction)))
            .child(measure);
            if let Some(background) = self.bar.style.background.clone() {
                row.style().background = Some(background);
            }
            let mut bar = self.bar;
            bar.collapsed = Some(fraction);
            (bar, Some(row))
        } else {
            // Compose と同じく、2 行のバーの色は折りたたんだ割合だけで決め、固定の振る舞いでは変えない。
            // Pixels の比較は -0 を 0 より小さいとするため、f32 で比べる
            (self.bar.scrolled(!two_rows && offset / px(1.) > 0.), None)
        };
        // EnterAlways では、隠している分だけバーや大きなタイトルの行を上へずらし、下端で切り取る
        let (bar_section, expanded_row) = match (enter_always, expanded_row) {
            (true, Some(row)) => (
                div().id("bar").flex_none().child(bar).child(
                    div()
                        .flex_none()
                        .overflow_hidden()
                        .when_some(natural_row, |this, height| this.h(height - px(hidden)))
                        .child(div().mt(px(-hidden)).child(row)),
                ),
                None,
            ),
            (true, None) => {
                let measure = canvas(
                    move |bounds, window, cx| {
                        let height = Some(bounds.size.height);
                        if *bar_height.read(cx) != height {
                            bar_height.update(cx, |bar_height, _| *bar_height = height);
                            window.request_animation_frame();
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full();
                (
                    div()
                        .id("bar")
                        .flex_none()
                        .overflow_hidden()
                        .when_some(natural_bar, |this, height| this.h(height - px(hidden)))
                        .child(div().relative().mt(px(-hidden)).child(bar).child(measure)),
                    None,
                )
            }
            (false, row) => (div().id("bar").flex_none().child(bar), row),
        };
        // 入力が終わったら、隠す途中・折りたたむ途中の位置から近い方の端へバネで寄せる
        // (Compose の `settleAppBar` のスナップ。フリングは無い)
        let scroll_end = (collapsing || hide_limit > 0.).then(|| {
            let hidden_state = hidden_state.clone();
            let content_offset = content_offset.clone();
            move |window: &mut Window, cx: &mut App| {
                // 入力から呼ばれるまでの間にバーの高さが変わることがあるため、上限は呼ばれた時点で測った高さから求める
                let limit = if two_rows { &measured.0 } else { &measured.1 };
                let limit = limit.read(cx).map_or(0., |height| height / px(1.));
                let current = if enter_always {
                    *hidden_state.read(cx)
                } else {
                    content_offset()
                };
                if current > 0. && current < limit {
                    let target = if current / limit < 0.5 { 0. } else { limit };
                    let now = cx.background_executor().now();
                    snap_state.update(cx, |snap, _| {
                        *snap = Some(Snap {
                            state: SpringState {
                                position: current,
                                velocity: 0.,
                            },
                            target,
                            last: now,
                            applied: current,
                        })
                    });
                    window.refresh();
                }
            }
        });
        // バーが動いた入力では内容をスクロールしない (Compose の `EnterAlwaysScrollBehavior.onPreScroll`)
        let pre_scroll =
            (hide_limit > 0.).then_some(move |delta: Pixels, window: &mut Window, cx: &mut App| {
                // Small のバーは操作ごと隠れるため、キーボードでフォーカスを内容の領域の外へ移している間は隠さない。
                // フォーカスのある操作が見えないまま、キーで実行されないようにする
                if !two_rows && delta / px(1.) < 0. && keyboard_outside {
                    return false;
                }
                let moved = hidden_state.update(cx, |hidden, _| {
                    let current = *hidden;
                    *hidden = (current - delta / px(1.)).clamp(0., hide_limit);
                    *hidden != current
                });
                if moved {
                    window.refresh();
                }
                moved
            });
        let mut scaffold = div()
            .id(self.id)
            .size_full()
            .flex()
            .flex_col()
            // バーと内容の中の要素の id がぶつからないよう、それぞれ別の id の下に置く
            .child(bar_section)
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .child(
                        ScrollArea::new("content")
                            .aria_label(label)
                            .track_scroll(&scroll)
                            .track_focus(&content_focus)
                            .when_some(pre_scroll, |this, handler| this.on_pre_scroll(handler))
                            .when_some(scroll_end, |this, handler| this.on_scroll_end(handler))
                            .flex_1()
                            .min_h_0()
                            .children(expanded_row)
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .flex_none()
                                    .when(collapsing, |this| this.min_h(viewport))
                                    .children(self.children),
                            ),
                    )
                    .when(content_focus_visible, |this| {
                        this.child(
                            div()
                                .absolute()
                                .top_0()
                                .left_0()
                                .right_0()
                                .bottom_0()
                                .border(dp(focus_ring::WIDTH))
                                .border_color(theme.color(focus_ring::COLOR))
                                .child(crate::util::reveal_focus_ring()),
                        )
                    }),
            );
        scaffold.style().refine(&self.style);
        scaffold
    }
}

#[cfg(test)]
mod tests {
    use gpui::{Context, Entity, Render, TestAppContext, VisualTestContext};
    use md3_theme::md3_color::ColorRole;

    use super::*;
    use crate::ButtonColors;

    /// 幅 `width` の中に `bar` が作るバーを置く
    struct BarView {
        bar: fn() -> TopAppBar,
        width: f32,
    }

    impl Render for BarView {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            div().w(px(self.width)).child((self.bar)())
        }
    }

    fn open(cx: &mut TestAppContext, width: f32, bar: fn() -> TopAppBar) -> &mut VisualTestContext {
        cx.update(crate::init);
        let (_, cx) = cx.add_window_view(move |window, cx| {
            cx.init_md3_theme(window);
            BarView { bar, width }
        });
        cx.run_until_parked();
        cx
    }

    /// 位置を測るため、容器を `role` の色で塗ったアイコンボタン
    fn button(id: &'static str, role: ColorRole) -> IconButton {
        IconButton::new(id, md3_icons::MORE_VERT, id).colors(ButtonColors {
            container: Some(role),
            ..ButtonColors::default()
        })
    }

    /// `role` の色で塗った矩形の x・y・幅・高さ。x の順に並べる
    fn filled(cx: &mut VisualTestContext, role: ColorRole) -> Vec<(f32, f32, f32, f32)> {
        cx.update(|window, cx| {
            let scale = window.scale_factor();
            let background: gpui::Background = cx.md3_theme().color(role).into();
            let mut rects: Vec<_> = window
                .painted_quads()
                .into_iter()
                .filter(|quad| quad.background == background)
                .map(|quad| {
                    let b = quad.bounds;
                    (
                        b.origin.x.0 / scale,
                        b.origin.y.0 / scale,
                        b.size.width.0 / scale,
                        b.size.height.0 / scale,
                    )
                })
                .collect();
            rects.sort_by(|a, b| a.0.total_cmp(&b.0));
            rects
        })
    }

    fn small() -> TopAppBar {
        TopAppBar::new("bar", "Title")
            .navigation_icon(button("navigation", ColorRole::Primary))
            .child(button("first", ColorRole::Tertiary))
            .child(button("second", ColorRole::Tertiary))
    }

    #[gpui::test]
    fn small_は高さ_64dp_の_surface_の容器に左右_4dp_を空けてアイコンを並べる(
        cx: &mut TestAppContext,
    ) {
        let cx = open(cx, 600.0, small);
        assert_eq!(
            filled(cx, ColorRole::Surface),
            vec![(0.0, 0.0, 600.0, 64.0)]
        );
        let navigation = filled(cx, ColorRole::Primary);
        let actions = filled(cx, ColorRole::Tertiary);
        assert_eq!(navigation.len(), 1);
        assert_eq!(actions.len(), 2);
        // アイコンボタンの容器は 48dp の配置枠の中央にある
        let inset = (48.0 - navigation[0].2) / 2.0;
        assert_eq!(navigation[0].0, 4.0 + inset);
        assert_eq!(navigation[0].1, (64.0 - navigation[0].3) / 2.0);
        assert_eq!(actions[1].0 + actions[1].2, 600.0 - 4.0 - inset);
        assert_eq!(actions[1].0 - actions[0].0, 48.0, "操作の間は空けないこと");
    }

    // gpui は debug_assertions のあるビルドでだけ debug_selector の位置を記録する
    #[cfg(debug_assertions)]
    #[gpui::test]
    fn タイトルはナビゲーションのアイコンの後ろか左端から_16dp_に置く(
        app: &mut TestAppContext,
    ) {
        let cx = open(app, 600.0, small);
        let title = cx
            .debug_bounds("md3-app-bar-title")
            .expect("タイトルを描くこと");
        // ナビゲーションのアイコンの領域 4 + 48 の後ろに、タイトルの領域の余白 4 を取る
        assert_eq!(f32::from(title.origin.x), 52.0);

        let cx = open(app, 600.0, || TopAppBar::new("bar", "Title"));
        let title = cx
            .debug_bounds("md3-app-bar-title")
            .expect("タイトルを描くこと");
        assert_eq!(f32::from(title.origin.x), 12.0);
    }

    #[cfg(debug_assertions)]
    #[gpui::test]
    fn 中央にそろえたタイトルはバーの幅の中央に置き_操作に重なればずらす(
        app: &mut TestAppContext,
    ) {
        let cx = open(app, 600.0, || {
            small().title_alignment(TopAppBarTitleAlignment::Center)
        });
        let title = cx
            .debug_bounds("md3-app-bar-title")
            .expect("タイトルを描くこと");
        assert_eq!(f32::from(title.center().x), 300.0);

        let cx = open(app, 320.0, || {
            TopAppBar::new("bar", "A long centered title")
                .title_alignment(TopAppBarTitleAlignment::Center)
                .child(button("first", ColorRole::Tertiary))
                .child(button("second", ColorRole::Tertiary))
                .child(button("third", ColorRole::Tertiary))
        });
        let title = cx
            .debug_bounds("md3-app-bar-title")
            .expect("タイトルを描くこと");
        let actions = filled(cx, ColorRole::Tertiary);
        let inset = (48.0 - actions[0].2) / 2.0;
        assert!(
            f32::from(title.right()) <= actions[0].0 - inset,
            "タイトルが操作に重ならないこと: {title:?} {actions:?}"
        );
        assert!(f32::from(title.origin.x) >= 12.0);
    }

    #[gpui::test]
    fn medium_と_large_は補足の文の有無で高さを変える(cx: &mut TestAppContext) {
        let cases: [(fn() -> TopAppBar, f32); 4] = [
            (
                || TopAppBar::new("bar", "Title").variant(TopAppBarVariant::Medium),
                112.0,
            ),
            (
                || {
                    TopAppBar::new("bar", "Title")
                        .variant(TopAppBarVariant::Medium)
                        .subtitle("Subtitle")
                },
                136.0,
            ),
            (
                || TopAppBar::new("bar", "Title").variant(TopAppBarVariant::Large),
                120.0,
            ),
            (
                || {
                    TopAppBar::new("bar", "Title")
                        .variant(TopAppBarVariant::Large)
                        .subtitle("Subtitle")
                },
                152.0,
            ),
        ];
        for (bar, height) in cases {
            let cx = open(cx, 600.0, bar);
            assert_eq!(
                filled(cx, ColorRole::Surface),
                vec![(0.0, 0.0, 600.0, height)]
            );
        }
    }

    /// 期待値は Compose の `placeTopAppBar`。下の行はタイトルが収まる高さまで伸び、最後の行の基準線を
    /// 下端から 24dp (Medium) か 28dp (Large) に置く。余白が行に収まらなければ収まるまで縮める。
    /// 既定の高さでは、どの書体でも余白は縮む
    // gpui は debug_assertions のあるビルドでだけ debug_selector の位置を記録する
    #[cfg(debug_assertions)]
    #[gpui::test]
    fn medium_と_large_の下の行はタイトルの下に収まるだけの余白を取る(
        app: &mut TestAppContext,
    ) {
        /// バー、バーの幅、バーの高さ、タイトルの下端
        type Case = (fn() -> TopAppBar, f32, f32, f32);
        let cases: [Case; 4] = [
            // 下の行 48dp に HeadlineMedium の 1 行 36dp を置き、残りの 12dp を余白にする
            (
                || TopAppBar::new("bar", "Title").variant(TopAppBarVariant::Medium),
                600.0,
                112.0,
                100.0,
            ),
            // 下の行 56dp に DisplaySmall の 1 行 44dp を置き、残りの 12dp を余白にする
            (
                || TopAppBar::new("bar", "Title").variant(TopAppBarVariant::Large),
                600.0,
                120.0,
                108.0,
            ),
            // 折り返して 2 行 72dp になると、行は 72dp に伸び、余白は無くなる
            (
                || {
                    TopAppBar::new("bar", "A medium title that wraps")
                        .variant(TopAppBarVariant::Medium)
                },
                300.0,
                136.0,
                136.0,
            ),
            // 改行を含む文も同じく 2 行になる
            (
                || TopAppBar::new("bar", "First\nSecond").variant(TopAppBarVariant::Medium),
                600.0,
                136.0,
                136.0,
            ),
        ];
        for (bar, width, height, bottom) in cases {
            let cx = open(app, width, bar);
            assert_eq!(
                filled(cx, ColorRole::Surface),
                vec![(0.0, 0.0, width, height)]
            );
            let title = cx
                .debug_bounds("md3-app-bar-title")
                .expect("タイトルを描くこと");
            assert_eq!(f32::from(title.bottom()), bottom);
        }
    }

    #[gpui::test]
    fn 補足の文に改行があっても描ける(app: &mut TestAppContext) {
        let cx = open(app, 600.0, || {
            TopAppBar::new("bar", "Title")
                .variant(TopAppBarVariant::Large)
                .subtitle("First\nSecond")
        });
        // 下の行 88dp に DisplaySmall の 44dp と TitleMedium の 2 行 48dp を置くと収まらず、行が 92dp に伸びる
        assert_eq!(
            filled(cx, ColorRole::Surface),
            vec![(0.0, 0.0, 600.0, 64.0 + 92.0)]
        );
    }

    #[gpui::test]
    fn small_は改行を含む文も_1_行に収める(app: &mut TestAppContext) {
        let cx = open(app, 600.0, || {
            TopAppBar::new("bar", "First\nSecond").subtitle("Sub\ntitle")
        });
        assert_eq!(
            filled(cx, ColorRole::Surface),
            vec![(0.0, 0.0, 600.0, 64.0)]
        );
    }

    /// `scrolled` を切り替えられるバーと、その下に置いた切り替えないバー
    struct ScrolledView {
        scrolled: bool,
    }

    impl Render for ScrolledView {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            div()
                .w(px(600.0))
                .child(TopAppBar::new("bar", "Title").scrolled(self.scrolled))
                .child(TopAppBar::new("other", "Other"))
        }
    }

    fn open_scrolled(cx: &mut TestAppContext) -> (Entity<ScrolledView>, &mut VisualTestContext) {
        cx.update(crate::init);
        let (view, cx) = cx.add_window_view(|window, cx| {
            cx.init_md3_theme(window);
            ScrolledView { scrolled: false }
        });
        cx.run_until_parked();
        (view, cx)
    }

    // gpui のバネは実時間 (`Instant::now`) で進み、テストの時計では進められないため、
    // 途中の色は確かめず、十分な時間の後に着くことだけを確かめる
    #[gpui::test]
    fn 内容が入り込むとスクロール中の色まで変わり_戻ると元の色に戻る(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = open_scrolled(cx);
        let bar = (0.0, 0.0, 600.0, 64.0);
        let other = (0.0, 64.0, 600.0, 64.0);
        assert_eq!(filled(cx, ColorRole::Surface), vec![bar, other]);
        // 切り替えないバーは元の色のまま
        for (scrolled, scrolled_rects, surface_rects) in [
            (true, vec![bar], vec![other]),
            (false, vec![], vec![bar, other]),
        ] {
            view.update(cx, |view, cx| {
                view.scrolled = scrolled;
                cx.notify();
            });
            cx.run_until_parked();
            // DefaultEffects のバネは 1 秒以内に収まる
            std::thread::sleep(std::time::Duration::from_secs(1));
            view.update(cx, |_, cx| cx.notify());
            cx.run_until_parked();
            assert_eq!(
                filled(cx, ColorRole::SurfaceContainer),
                scrolled_rects,
                "scrolled={scrolled}"
            );
            assert_eq!(
                filled(cx, ColorRole::Surface),
                surface_rects,
                "scrolled={scrolled}"
            );
        }
    }

    #[gpui::test]
    fn モーションを減らす設定ではスクロール中の色をすぐに描く(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = open_scrolled(cx);
        cx.update(|_, cx| cx.set_reduce_motion(true));
        view.update(cx, |view, cx| {
            view.scrolled = true;
            cx.notify();
        });
        cx.run_until_parked();
        assert_eq!(
            filled(cx, ColorRole::SurfaceContainer),
            vec![(0.0, 0.0, 600.0, 64.0)]
        );
        assert_eq!(
            filled(cx, ColorRole::Surface),
            vec![(0.0, 64.0, 600.0, 64.0)]
        );
    }

    /// `bar` のバー (既定は Large) と、高さ `content` の赤い内容を持つ `TopAppBarScaffold` を描くビュー
    struct ScaffoldView {
        bar: fn() -> TopAppBar,
        behavior: TopAppBarScrollBehavior,
        content: f32,
        height: f32,
        /// 内容の末尾に足す、フォーカスを受ける要素
        added: Option<gpui::FocusHandle>,
    }

    impl Render for ScaffoldView {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            div().h(px(self.height)).child(
                TopAppBarScaffold::new("scaffold", (self.bar)())
                    .scroll_behavior(self.behavior)
                    .child(div().flex_none().h(px(self.content)).bg(gpui::red()))
                    .children(
                        self.added
                            .as_ref()
                            .map(|handle| div().id("added").track_focus(handle).h(px(10.))),
                    ),
            )
        }
    }

    fn open_scaffold(
        cx: &mut TestAppContext,
        behavior: TopAppBarScrollBehavior,
        content: f32,
    ) -> (Entity<ScaffoldView>, &mut VisualTestContext) {
        cx.update(crate::init);
        let (view, cx) = cx.add_window_view(move |window, cx| {
            cx.init_md3_theme(window);
            cx.set_reduce_motion(true);
            ScaffoldView {
                bar: || TopAppBar::new("bar", "Title").variant(TopAppBarVariant::Large),
                behavior,
                content,
                height: 1080.,
                added: None,
            }
        });
        frame(cx);
        frame(cx);
        (view, cx)
    }

    fn frame(cx: &mut VisualTestContext) {
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
    }

    fn wheel(cx: &mut VisualTestContext, y: f32) {
        wheel_at(cx, 200., y);
    }

    /// 上端から `at` の位置で、縦に `y` だけホイールを回す
    fn wheel_at(cx: &mut VisualTestContext, at: f32, y: f32) {
        cx.simulate_event(gpui::ScrollEvent {
            position: gpui::point(px(500.), px(at)),
            delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(y))),
            ..Default::default()
        });
        frame(cx);
        frame(cx);
    }

    /// 赤い内容の上端
    fn content_top(cx: &mut VisualTestContext) -> f32 {
        cx.update(|window, _| {
            let scale = window.scale_factor();
            window
                .painted_quads()
                .into_iter()
                .find(|quad| quad.background == gpui::red().into())
                .map(|quad| quad.bounds.origin.y.0 / scale)
                .expect("内容を描くこと")
        })
    }

    /// 上端の高さ 64 の行を塗った色
    fn top_row_color(cx: &mut VisualTestContext) -> Option<Hsla> {
        cx.update(|window, _| {
            let scale = window.scale_factor();
            let width = window.viewport_size().width;
            window
                .painted_quads()
                .into_iter()
                .find(|quad| {
                    quad.bounds.origin.y.0 == 0.
                        && quad.bounds.size.height.0 / scale == 64.
                        && quad.bounds.size.width.0 / scale == width / px(1.)
                })
                .and_then(|quad| quad.background.as_solid())
        })
    }

    /// 大きなタイトルの行の高さ
    fn expanded_row_height(cx: &mut VisualTestContext) -> f32 {
        filled(cx, ColorRole::Surface)
            .into_iter()
            .find(|rect| rect.1 == 64.)
            .map(|rect| rect.3)
            .expect("大きなタイトルの行を描くこと")
    }

    #[gpui::test]
    fn 折りたたむ振る舞いでは大きなタイトルの行を内容と一緒にスクロールし_上の行の色を変える(
        cx: &mut TestAppContext,
    ) {
        let (_, cx) = open_scaffold(cx, TopAppBarScrollBehavior::ExitUntilCollapsed, 2000.);
        let (container, scrolled) = cx.update(|_, cx| {
            let theme = cx.md3_theme();
            (
                theme.color(ColorRole::Surface),
                theme.color(ColorRole::SurfaceContainer),
            )
        });
        // 上の行の高さは 64 で、その下に大きなタイトルの行が続き、内容はその下から始まる
        assert_eq!(top_row_color(cx), Some(container));
        let row_height = expanded_row_height(cx);
        assert_eq!(content_top(cx), 64. + row_height);
        wheel(cx, -(row_height / 2.));
        assert_eq!(
            content_top(cx),
            64. + row_height / 2.,
            "内容はスクロールの量だけ動くこと"
        );
        let half = easing(supplement::CONTAINER_COLOR_EASING)(0.5);
        assert_eq!(
            top_row_color(cx),
            Some(container.blend(scrolled.opacity(half))),
            "途中では折りたたんだ割合で色を重ねること"
        );
        wheel(cx, -1000.);
        assert_eq!(
            top_row_color(cx),
            Some(scrolled),
            "折りたたむとスクロール中の色で塗ること"
        );
        wheel(cx, 2000.);
        assert_eq!(
            content_top(cx),
            64. + row_height,
            "先頭に戻ると元の高さに戻ること"
        );
        assert_eq!(top_row_color(cx), Some(container));
    }

    #[gpui::test]
    fn 折りたたむ振る舞いでは内容が短くても最後まで折りたためる(
        cx: &mut TestAppContext,
    ) {
        let (_, cx) = open_scaffold(cx, TopAppBarScrollBehavior::ExitUntilCollapsed, 100.);
        let scrolled = cx.update(|_, cx| cx.md3_theme().color(ColorRole::SurfaceContainer));
        wheel(cx, -1000.);
        assert_eq!(top_row_color(cx), Some(scrolled));
        assert_eq!(content_top(cx), 64., "内容は上の行の直下まで動くこと");
    }

    #[gpui::test]
    fn 折りたたんだ後に内容が縮んでも_折りたたんだまま内容を上の行の直下に置く(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = open_scaffold(cx, TopAppBarScrollBehavior::ExitUntilCollapsed, 2000.);
        let (container, scrolled) = cx.update(|_, cx| {
            let theme = cx.md3_theme();
            (
                theme.color(ColorRole::Surface),
                theme.color(ColorRole::SurfaceContainer),
            )
        });
        wheel(cx, -3000.);
        view.update(cx, |view, cx| {
            view.content = 10.;
            cx.notify();
        });
        frame(cx);
        frame(cx);
        assert_eq!(top_row_color(cx), Some(scrolled));
        assert_eq!(content_top(cx), 64.);
        wheel(cx, 3000.);
        assert_eq!(top_row_color(cx), Some(container));
    }

    #[gpui::test]
    fn 折りたたんだ後に領域が広がると_スクロールの位置に合わせて広げる(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = open_scaffold(cx, TopAppBarScrollBehavior::ExitUntilCollapsed, 100.);
        let scrolled = cx.update(|_, cx| cx.md3_theme().color(ColorRole::SurfaceContainer));
        view.update(cx, |view, cx| {
            view.height = 400.;
            cx.notify();
        });
        frame(cx);
        frame(cx);
        let row_height = expanded_row_height(cx);
        wheel(cx, -1000.);
        assert_eq!(top_row_color(cx), Some(scrolled));
        // 広がった分だけ余白が足りず、スクロールの位置が戻って下の行が半分見える。
        // 内容はまだ領域に収まらないため、スクロールできるかは変わらない
        view.update(cx, |view, cx| {
            view.height = 400. + row_height / 2.;
            cx.notify();
        });
        frame(cx);
        frame(cx);
        assert_eq!(content_top(cx), 64. + row_height / 2.);
        assert_ne!(
            top_row_color(cx),
            Some(scrolled),
            "下の行が見える間は折りたたみきった色にしないこと"
        );
        wheel(cx, -1000.);
        assert_eq!(
            content_top(cx),
            64.,
            "広がった後も末尾までスクロールすると内容は上の行の直下まで届くこと"
        );
        assert_eq!(top_row_color(cx), Some(scrolled));
    }

    /// 下の行の高さは `medium_と_large_は補足の文の有無で高さを変える` などと同じ値 (バーの高さから上の行の 64dp を除く)
    #[gpui::test]
    fn 折りたたむ振る舞いでは_medium_や補足の文や複数行のタイトルでも下の行の高さだけ折りたたむ(
        app: &mut TestAppContext,
    ) {
        let cases: [(fn() -> TopAppBar, f32); 4] = [
            (
                || TopAppBar::new("bar", "Title").variant(TopAppBarVariant::Medium),
                48.,
            ),
            (
                || {
                    TopAppBar::new("bar", "Title")
                        .variant(TopAppBarVariant::Medium)
                        .subtitle("Subtitle")
                },
                72.,
            ),
            (
                || {
                    TopAppBar::new("bar", "Title")
                        .variant(TopAppBarVariant::Large)
                        .subtitle("Subtitle")
                },
                88.,
            ),
            // 2 行のタイトルで下の行が 72dp に伸びる
            (
                || TopAppBar::new("bar", "First\nSecond").variant(TopAppBarVariant::Medium),
                72.,
            ),
        ];
        for (bar, row_height) in cases {
            let (view, cx) = open_scaffold(app, TopAppBarScrollBehavior::ExitUntilCollapsed, 2000.);
            view.update(cx, |view, cx| {
                view.bar = bar;
                cx.notify();
            });
            frame(cx);
            frame(cx);
            let (container, scrolled) = cx.update(|_, cx| {
                let theme = cx.md3_theme();
                (
                    theme.color(ColorRole::Surface),
                    theme.color(ColorRole::SurfaceContainer),
                )
            });
            assert_eq!(expanded_row_height(cx), row_height);
            assert_eq!(content_top(cx), 64. + row_height);
            wheel(cx, -(row_height / 2.));
            assert_eq!(content_top(cx), 64. + row_height / 2.);
            let half = easing(supplement::CONTAINER_COLOR_EASING)(0.5);
            assert_eq!(
                top_row_color(cx),
                Some(container.blend(scrolled.opacity(half))),
                "下の行の高さの半分で折りたたみの半分の色にすること"
            );
            wheel(cx, -(row_height / 2.));
            assert_eq!(content_top(cx), 64.);
            assert_eq!(top_row_color(cx), Some(scrolled));
        }
    }

    #[gpui::test]
    fn 現す振る舞いでは_small_のバー全体をホイールで隠し_上へ回すとすぐに現す(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = open_scaffold(cx, TopAppBarScrollBehavior::EnterAlways, 2000.);
        view.update(cx, |view, cx| {
            view.bar = || TopAppBar::new("bar", "Title");
            cx.notify();
        });
        frame(cx);
        frame(cx);
        assert_eq!(content_top(cx), 64.);
        // バーが動いた入力では内容をスクロールしない
        wheel(cx, -30.);
        assert_eq!(content_top(cx), 34.);
        // 残りの 34 で隠しきる入力も、内容をスクロールしない
        wheel(cx, -100.);
        assert_eq!(content_top(cx), 0.);
        // 隠しきった後は内容をスクロールする
        wheel(cx, -100.);
        assert_eq!(content_top(cx), -100.);
        // 内容の途中からでも、上へ回すとまずバーを現す
        wheel(cx, 10.);
        assert_eq!(content_top(cx), 10. - 100.);
        wheel(cx, 1000.);
        assert_eq!(content_top(cx), 64. - 100.);
        wheel(cx, 1000.);
        assert_eq!(content_top(cx), 64.);
        // 現れたバーが入力の位置を覆うと、その位置の入力ではバーを動かさない
        wheel(cx, -1000.);
        assert_eq!(content_top(cx), 0.);
        wheel_at(cx, 20., 30.);
        assert_eq!(content_top(cx), 30.);
        wheel_at(cx, 20., 30.);
        assert_eq!(content_top(cx), 30.);
        wheel_at(cx, 200., 30.);
        assert_eq!(content_top(cx), 60.);
        // 振る舞いを切り替えて戻すと、隠していない位置から始める
        wheel(cx, -1000.);
        assert_eq!(content_top(cx), 0.);
        for behavior in [
            TopAppBarScrollBehavior::Pinned,
            TopAppBarScrollBehavior::EnterAlways,
        ] {
            view.update(cx, |view, cx| {
                view.behavior = behavior;
                cx.notify();
            });
            frame(cx);
            frame(cx);
        }
        assert_eq!(content_top(cx), 64.);
    }

    #[gpui::test]
    fn 現す振る舞いでは横の量が縦の量以上の入力でバーを動かさず_キーボードでバーの操作へ移ると現す(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = open_scaffold(cx, TopAppBarScrollBehavior::EnterAlways, 2000.);
        view.update(cx, |view, cx| {
            view.bar = || {
                TopAppBar::new("bar", "Title").navigation_icon(button("nav", ColorRole::OnSurface))
            };
            cx.notify();
        });
        frame(cx);
        frame(cx);
        cx.simulate_event(gpui::ScrollEvent {
            position: gpui::point(px(500.), px(200.)),
            delta: gpui::ScrollDelta::Pixels(gpui::point(px(40.), px(-1.))),
            ..Default::default()
        });
        frame(cx);
        // バーは上端に留まり、入力は内容へ届いて内容が 1 だけスクロールする
        assert!(top_row_color(cx).is_some(), "バーを動かさないこと");
        assert_eq!(content_top(cx), 63.);
        wheel(cx, -1000.);
        assert_eq!(content_top(cx), -1.);
        cx.update(|window, _| window.activate_window());
        cx.simulate_keystrokes("tab");
        frame(cx);
        frame(cx);
        assert_eq!(
            content_top(cx),
            64. - 1.,
            "ナビゲーションのアイコンへ移るとバーを現すこと"
        );
        // キーボードでバーの操作にフォーカスがある間は、隠す向きの入力を内容に届ける
        wheel(cx, -100.);
        assert_eq!(content_top(cx), 64. - 101.);
        // 内容の領域へフォーカスを戻すと、また隠せる
        cx.simulate_keystrokes("tab");
        frame(cx);
        wheel(cx, -1000.);
        assert_eq!(content_top(cx), -101.);
    }

    #[gpui::test]
    fn 現す振る舞いでは同じ更新で内容に足した要素へキーボードでフォーカスを移してもバーを現さない(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = open_scaffold(cx, TopAppBarScrollBehavior::EnterAlways, 2000.);
        view.update(cx, |view, cx| {
            view.bar = || TopAppBar::new("bar", "Title");
            cx.notify();
        });
        frame(cx);
        frame(cx);
        wheel(cx, -1000.);
        assert_eq!(content_top(cx), 0.);
        cx.update(|window, _| window.activate_window());
        cx.simulate_keystrokes("a");
        view.update_in(cx, |view, window, cx| {
            let handle = cx.focus_handle();
            window.focus(&handle, cx);
            view.added = Some(handle);
            cx.notify();
        });
        frame(cx);
        frame(cx);
        assert_eq!(content_top(cx), 0., "バーを現さないこと");
        // フォーカスが内容の中にあるため、少し現したバーを隠す向きの入力で隠せる
        wheel(cx, 30.);
        assert_eq!(content_top(cx), 30.);
        wheel(cx, -100.);
        assert_eq!(content_top(cx), 0.);
    }

    #[gpui::test]
    fn 現す振る舞いではクリックで移したフォーカスの後にキーを押してもバーを隠せる(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = open_scaffold(cx, TopAppBarScrollBehavior::EnterAlways, 2000.);
        view.update(cx, |view, cx| {
            view.bar = || {
                TopAppBar::new("bar", "Title").navigation_icon(button("nav", ColorRole::OnSurface))
            };
            cx.notify();
        });
        frame(cx);
        frame(cx);
        cx.update(|window, _| window.activate_window());
        // ナビゲーションのアイコン (左端の 48 の範囲) をクリックしてフォーカスを移し、何もしないキーを押す
        cx.simulate_click(gpui::point(px(28.), px(32.)), gpui::Modifiers::none());
        frame(cx);
        cx.simulate_keystrokes("a");
        frame(cx);
        wheel(cx, -1000.);
        assert_eq!(content_top(cx), 0., "バーを隠すこと");
    }

    #[gpui::test]
    fn 現す振る舞いでは_large_の大きなタイトルの行だけを隠し_上の行の色を変える(
        cx: &mut TestAppContext,
    ) {
        let (_, cx) = open_scaffold(cx, TopAppBarScrollBehavior::EnterAlways, 2000.);
        let (container, scrolled) = cx.update(|_, cx| {
            let theme = cx.md3_theme();
            (
                theme.color(ColorRole::Surface),
                theme.color(ColorRole::SurfaceContainer),
            )
        });
        let row_height = expanded_row_height(cx);
        assert_eq!(content_top(cx), 64. + row_height);
        assert_eq!(top_row_color(cx), Some(container));
        wheel(cx, -(row_height / 2.));
        assert_eq!(content_top(cx), 64. + row_height / 2.);
        let half = easing(supplement::CONTAINER_COLOR_EASING)(0.5);
        assert_eq!(
            top_row_color(cx),
            Some(container.blend(scrolled.opacity(half))),
            "行の高さの半分を隠すと折りたたみの半分の色にすること"
        );
        let row_top = cx.update(|window, _| {
            let scale = window.scale_factor();
            window
                .painted_quads()
                .into_iter()
                .find(|quad| quad.bounds.size.height.0 / scale == row_height)
                .map(|quad| quad.bounds.origin.y.0 / scale)
        });
        assert_eq!(
            row_top,
            Some(64. - row_height / 2.),
            "大きなタイトルの行は上へずらして下端を見せること"
        );
        wheel(cx, -1000.);
        assert_eq!(content_top(cx), 64., "上の行は隠さないこと");
        assert_eq!(top_row_color(cx), Some(scrolled));
        wheel(cx, -100.);
        assert_eq!(content_top(cx), 64. - 100.);
        wheel(cx, 1000.);
        assert_eq!(content_top(cx), 64. + row_height - 100.);
        assert_eq!(top_row_color(cx), Some(container));
    }

    #[gpui::test]
    fn 固定の振る舞いでは_large_のバーの高さも色も変えない(
        cx: &mut TestAppContext,
    ) {
        let (_, cx) = open_scaffold(cx, TopAppBarScrollBehavior::Pinned, 2000.);
        let before = filled(cx, ColorRole::Surface);
        let top = content_top(cx);
        wheel(cx, -100.);
        assert_eq!(content_top(cx), top - 100.);
        assert_eq!(filled(cx, ColorRole::Surface), before);
        assert_eq!(filled(cx, ColorRole::SurfaceContainer), vec![]);
    }

    #[gpui::test]
    fn 固定の振る舞いでは_small_のバーの高さを変えずにスクロール中の色で塗る(
        cx: &mut TestAppContext,
    ) {
        let (view, cx) = open_scaffold(cx, TopAppBarScrollBehavior::Pinned, 2000.);
        view.update(cx, |view, cx| {
            view.bar = || TopAppBar::new("bar", "Title");
            cx.notify();
        });
        frame(cx);
        frame(cx);
        let width = cx.update(|window, _| window.viewport_size().width / px(1.));
        let [(_, _, _, height)] = filled(cx, ColorRole::Surface)[..] else {
            panic!("バーを 1 つの矩形で塗ること")
        };
        let top = content_top(cx);
        assert_eq!(top, height);
        wheel(cx, -100.);
        assert_eq!(content_top(cx), top - 100.);
        assert_eq!(
            filled(cx, ColorRole::SurfaceContainer),
            vec![(0., 0., width, height)],
            "高さを変えずにスクロール中の色で塗ること"
        );
        // 内容が縮んでスクロールできなくなると、位置が先頭に戻り、元の色に戻る
        view.update(cx, |view, cx| {
            view.content = 10.;
            cx.notify();
        });
        frame(cx);
        frame(cx);
        assert_eq!(filled(cx, ColorRole::SurfaceContainer), vec![]);
    }

    /// `ms` ミリ秒進めて、次のフレームを描く
    fn wait(cx: &mut VisualTestContext, ms: u64) {
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(ms));
        frame(cx);
        frame(cx);
    }

    fn small_scaffold(
        cx: &mut TestAppContext,
        behavior: TopAppBarScrollBehavior,
    ) -> &mut VisualTestContext {
        let (view, cx) = open_scaffold(cx, behavior, 2000.);
        view.update(cx, |view, cx| {
            view.bar = || TopAppBar::new("bar", "Title");
            cx.notify();
        });
        frame(cx);
        frame(cx);
        cx
    }

    #[gpui::test]
    fn 現す振る舞いでは入力が途切れると隠す途中のバーを近い方の端へ寄せる(
        cx: &mut TestAppContext,
    ) {
        let cx = small_scaffold(cx, TopAppBarScrollBehavior::EnterAlways);
        // 64 のうち 30 だけ隠した位置は、半分未満なので現した位置へ寄せる
        wheel(cx, -30.);
        assert_eq!(content_top(cx), 34.);
        wait(cx, 100);
        assert_eq!(content_top(cx), 34., "入力が途切れるまでは寄せないこと");
        wait(cx, 50);
        assert_eq!(content_top(cx), 64.);
        // 途切れる前の入力は待つ時間を延ばす。半分以上隠した位置は隠した位置へ寄せる
        wheel(cx, -20.);
        wait(cx, 100);
        wheel(cx, -20.);
        wait(cx, 100);
        assert_eq!(content_top(cx), 24.);
        wait(cx, 50);
        assert_eq!(content_top(cx), 0.);
        // 隠しきった後は内容をスクロールするだけで、寄せない
        wheel(cx, -100.);
        wait(cx, 1000);
        assert_eq!(content_top(cx), -100.);
    }

    #[gpui::test]
    fn 現す振る舞いの寄せる動きはバネで進め_途中でバーが動くとやめる(
        cx: &mut TestAppContext,
    ) {
        let cx = small_scaffold(cx, TopAppBarScrollBehavior::EnterAlways);
        cx.update(|_, cx| cx.set_reduce_motion(false));
        wheel(cx, -40.);
        wait(cx, 150);
        wait(cx, 16);
        let moving = content_top(cx);
        assert!(
            0. < moving && moving < 24.,
            "途中の位置を描くこと: {moving}"
        );
        // 寄せている途中で上へ回すと、寄せるのをやめて入力の分だけ現す
        wheel(cx, 5.);
        let moved = content_top(cx);
        assert_eq!(moved, moving + 5.);
        wait(cx, 100);
        assert_eq!(content_top(cx), moved);
        // 入力が途切れると、その位置から改めて寄せる
        for _ in 0..100 {
            wait(cx, 16);
        }
        assert_eq!(
            content_top(cx),
            0.,
            "半分以上隠した位置から隠した位置へ寄せること"
        );
    }

    #[gpui::test]
    fn 折りたたむ振る舞いでは入力が途切れると内容をスクロールして近い方の高さへ寄せる(
        cx: &mut TestAppContext,
    ) {
        let (_, cx) = open_scaffold(cx, TopAppBarScrollBehavior::ExitUntilCollapsed, 2000.);
        let row_height = expanded_row_height(cx);
        wheel(cx, -(row_height / 2. - 1.));
        wait(cx, 150);
        assert_eq!(content_top(cx), 64. + row_height);
        wheel(cx, -(row_height / 2. + 1.));
        wait(cx, 150);
        assert_eq!(content_top(cx), 64.);
        // 折りたたんだ高さを超えてスクロールした位置は動かさない
        wheel(cx, -100.);
        wait(cx, 1000);
        assert_eq!(content_top(cx), -36.);
    }

    #[gpui::test]
    fn 固定の振る舞いでは入力が途切れても内容を動かさない(
        cx: &mut TestAppContext,
    ) {
        let (_, cx) = open_scaffold(cx, TopAppBarScrollBehavior::Pinned, 2000.);
        let top = content_top(cx);
        wheel(cx, -30.);
        wait(cx, 1000);
        assert_eq!(content_top(cx), top - 30.);
    }
}
