//! md3-components のコンポーネントを並べて表示するギャラリー。
// Web 版は `start` から起動するので、wasm では `main` を置かない。
#![cfg_attr(target_family = "wasm", no_main)]

mod app_bar_page;
mod badge_page;
mod bottom_sheet_page;
mod button_group_page;
mod button_page;
mod card_page;
mod carousel_page;
mod checkbox_page;
mod chip_page;
mod date_picker_page;
mod dialog_page;
mod divider_page;
mod fab_page;
mod floating_toolbar_page;
mod icon_button_page;
mod list_page;
mod menu_page;
mod navigation_bar_page;
mod navigation_drawer_page;
mod navigation_rail_page;
mod progress_indicator_page;
mod radio_button_page;
mod scroll_page;
mod search_bar_page;
mod segmented_button_page;
mod select_page;
mod side_sheet_page;
mod slider_page;
mod snackbar_page;
mod split_button_page;
mod switch_page;
mod tabs_page;
mod text_field_page;
mod theme_page;
mod time_input_page;
mod time_picker_page;
mod tooltip_page;

use gpui::{
    AnyView, App, AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render,
    Styled as _, Window, WindowOptions, div,
};
use md3_components::{Button, ButtonVariant};
use md3_theme::ThemeExt as _;
use md3_theme::md3_color::ColorRole;

use crate::app_bar_page::AppBarPage;
use crate::badge_page::BadgePage;
use crate::bottom_sheet_page::BottomSheetPage;
use crate::button_group_page::ButtonGroupPage;
use crate::button_page::ButtonPage;
use crate::card_page::CardPage;
use crate::carousel_page::CarouselPage;
use crate::checkbox_page::CheckboxPage;
use crate::chip_page::ChipPage;
use crate::date_picker_page::DatePickerPage;
use crate::dialog_page::DialogPage;
use crate::divider_page::DividerPage;
use crate::fab_page::FabPage;
use crate::floating_toolbar_page::FloatingToolbarPage;
use crate::icon_button_page::IconButtonPage;
use crate::list_page::ListPage;
use crate::menu_page::MenuPage;
use crate::navigation_bar_page::NavigationBarPage;
use crate::navigation_drawer_page::NavigationDrawerPage;
use crate::navigation_rail_page::NavigationRailPage;
use crate::progress_indicator_page::ProgressIndicatorPage;
use crate::radio_button_page::RadioButtonPage;
use crate::search_bar_page::SearchBarPage;
use crate::segmented_button_page::SegmentedButtonPage;
use crate::select_page::SelectPage;
use crate::side_sheet_page::SideSheetPage;
use crate::slider_page::SliderPage;
use crate::snackbar_page::SnackbarPage;
use crate::split_button_page::SplitButtonPage;
use crate::switch_page::SwitchPage;
use crate::tabs_page::TabsPage;
use crate::text_field_page::TextFieldPage;
use crate::theme_page::ThemePage;
use crate::time_input_page::TimeInputPage;
use crate::time_picker_page::TimePickerPage;
use crate::tooltip_page::TooltipPage;

/// 表示するページ
#[derive(Clone, Copy, PartialEq)]
enum Page {
    Theme,
    Button,
    ButtonGroup,
    SplitButton,
    IconButton,
    Checkbox,
    RadioButton,
    Switch,
    Divider,
    ProgressIndicator,
    Badge,
    Card,
    Carousel,
    Fab,
    SegmentedButton,
    Slider,
    Tabs,
    Chip,
    Tooltip,
    Snackbar,
    AppBar,
    FloatingToolbar,
    List,
    NavigationBar,
    NavigationDrawer,
    NavigationRail,
    BottomSheet,
    SideSheet,
    SearchBar,
    TimeInput,
    TimePicker,
    DatePicker,
    Menu,
    Dialog,
    Select,
    TextField,
}

/// ギャラリーのルート。各ページの状態は持たず、ページのエンティティと表示中のページだけを持つ
struct Gallery {
    page: Page,
    theme_page: Entity<ThemePage>,
    button_page: Entity<ButtonPage>,
    button_group_page: Entity<ButtonGroupPage>,
    split_button_page: Entity<SplitButtonPage>,
    icon_button_page: Entity<IconButtonPage>,
    checkbox_page: Entity<CheckboxPage>,
    radio_button_page: Entity<RadioButtonPage>,
    switch_page: Entity<SwitchPage>,
    divider_page: Entity<DividerPage>,
    progress_indicator_page: Entity<ProgressIndicatorPage>,
    badge_page: Entity<BadgePage>,
    card_page: Entity<CardPage>,
    carousel_page: Entity<CarouselPage>,
    fab_page: Entity<FabPage>,
    segmented_button_page: Entity<SegmentedButtonPage>,
    slider_page: Entity<SliderPage>,
    tabs_page: Entity<TabsPage>,
    chip_page: Entity<ChipPage>,
    tooltip_page: Entity<TooltipPage>,
    snackbar_page: Entity<SnackbarPage>,
    app_bar_page: Entity<AppBarPage>,
    floating_toolbar_page: Entity<FloatingToolbarPage>,
    list_page: Entity<ListPage>,
    navigation_bar_page: Entity<NavigationBarPage>,
    navigation_drawer_page: Entity<NavigationDrawerPage>,
    bottom_sheet_page: Entity<BottomSheetPage>,
    side_sheet_page: Entity<SideSheetPage>,
    search_bar_page: Entity<SearchBarPage>,
    time_input_page: Entity<TimeInputPage>,
    time_picker_page: Entity<TimePickerPage>,
    date_picker_page: Entity<DatePickerPage>,
    navigation_rail_page: Entity<NavigationRailPage>,
    menu_page: Entity<MenuPage>,
    dialog_page: Entity<DialogPage>,
    select_page: Entity<SelectPage>,
    text_field_page: Entity<TextFieldPage>,
}

impl Gallery {
    fn new(cx: &mut Context<Self>) -> Self {
        Self {
            page: Page::Theme,
            theme_page: cx.new(|_| ThemePage),
            button_page: cx.new(|_| ButtonPage::default()),
            button_group_page: cx.new(|_| ButtonGroupPage::default()),
            split_button_page: cx.new(|_| SplitButtonPage::default()),
            icon_button_page: cx.new(|_| IconButtonPage::default()),
            checkbox_page: cx.new(CheckboxPage::new),
            radio_button_page: cx.new(|_| RadioButtonPage::default()),
            switch_page: cx.new(|_| SwitchPage::default()),
            divider_page: cx.new(|_| DividerPage),
            progress_indicator_page: cx.new(|_| ProgressIndicatorPage::default()),
            badge_page: cx.new(|_| BadgePage),
            card_page: cx.new(|_| CardPage::default()),
            carousel_page: cx.new(|_| CarouselPage::default()),
            fab_page: cx.new(|_| FabPage::default()),
            segmented_button_page: cx.new(|_| SegmentedButtonPage::default()),
            slider_page: cx.new(|_| SliderPage::default()),
            tabs_page: cx.new(TabsPage::new),
            chip_page: cx.new(ChipPage::new),
            tooltip_page: cx.new(|_| TooltipPage::default()),
            snackbar_page: cx.new(SnackbarPage::new),
            app_bar_page: cx.new(AppBarPage::new),
            floating_toolbar_page: cx.new(|_| FloatingToolbarPage),
            list_page: cx.new(|_| ListPage::default()),
            navigation_bar_page: cx.new(NavigationBarPage::new),
            navigation_drawer_page: cx.new(NavigationDrawerPage::new),
            bottom_sheet_page: cx.new(BottomSheetPage::new),
            side_sheet_page: cx.new(SideSheetPage::new),
            search_bar_page: cx.new(SearchBarPage::new),
            time_input_page: cx.new(TimeInputPage::new),
            time_picker_page: cx.new(TimePickerPage::new),
            date_picker_page: cx.new(DatePickerPage::new),
            navigation_rail_page: cx.new(NavigationRailPage::new),
            menu_page: cx.new(|_| MenuPage::default()),
            dialog_page: cx.new(DialogPage::new),
            select_page: cx.new(|_| SelectPage::default()),
            text_field_page: cx.new(|_| TextFieldPage::default()),
        }
    }
}

impl Render for Gallery {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tab = |page: Page, label: &'static str, cx: &mut Context<Self>| {
            Button::new(label)
                .variant(if self.page == page {
                    ButtonVariant::FilledTonal
                } else {
                    ButtonVariant::Text
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.page = page;
                    cx.notify();
                }))
                .child(gpui::text!(label))
        };
        let page: AnyView = match self.page {
            Page::Theme => self.theme_page.clone().into(),
            Page::Button => self.button_page.clone().into(),
            Page::ButtonGroup => self.button_group_page.clone().into(),
            Page::SplitButton => self.split_button_page.clone().into(),
            Page::IconButton => self.icon_button_page.clone().into(),
            Page::Checkbox => self.checkbox_page.clone().into(),
            Page::RadioButton => self.radio_button_page.clone().into(),
            Page::Switch => self.switch_page.clone().into(),
            Page::Divider => self.divider_page.clone().into(),
            Page::ProgressIndicator => self.progress_indicator_page.clone().into(),
            Page::Badge => self.badge_page.clone().into(),
            Page::Card => self.card_page.clone().into(),
            Page::Carousel => self.carousel_page.clone().into(),
            Page::Fab => self.fab_page.clone().into(),
            Page::SegmentedButton => self.segmented_button_page.clone().into(),
            Page::Slider => self.slider_page.clone().into(),
            Page::Tabs => self.tabs_page.clone().into(),
            Page::Chip => self.chip_page.clone().into(),
            Page::Tooltip => self.tooltip_page.clone().into(),
            Page::Snackbar => self.snackbar_page.clone().into(),
            Page::AppBar => self.app_bar_page.clone().into(),
            Page::FloatingToolbar => self.floating_toolbar_page.clone().into(),
            Page::List => self.list_page.clone().into(),
            Page::NavigationBar => self.navigation_bar_page.clone().into(),
            Page::NavigationDrawer => self.navigation_drawer_page.clone().into(),
            Page::BottomSheet => self.bottom_sheet_page.clone().into(),
            Page::SideSheet => self.side_sheet_page.clone().into(),
            Page::SearchBar => self.search_bar_page.clone().into(),
            Page::TimeInput => self.time_input_page.clone().into(),
            Page::TimePicker => self.time_picker_page.clone().into(),
            Page::DatePicker => self.date_picker_page.clone().into(),
            Page::NavigationRail => self.navigation_rail_page.clone().into(),
            Page::Menu => self.menu_page.clone().into(),
            Page::Dialog => self.dialog_page.clone().into(),
            Page::Select => self.select_page.clone().into(),
            Page::TextField => self.text_field_page.clone().into(),
        };
        md3_components::root(
            div()
                .size_full()
                .flex()
                .flex_col()
                .bg(cx.md3_theme().color(ColorRole::Surface))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .p_2()
                        .child(tab(Page::Theme, "Theme", cx))
                        .child(tab(Page::Button, "Button", cx))
                        .child(tab(Page::ButtonGroup, "Button group", cx))
                        .child(tab(Page::SplitButton, "Split button", cx))
                        .child(tab(Page::IconButton, "Icon button", cx))
                        .child(tab(Page::Checkbox, "Checkbox", cx))
                        .child(tab(Page::RadioButton, "Radio button", cx))
                        .child(tab(Page::Switch, "Switch", cx))
                        .child(tab(Page::Divider, "Divider", cx))
                        .child(tab(Page::ProgressIndicator, "Progress & loading", cx))
                        .child(tab(Page::Badge, "Badge", cx))
                        .child(tab(Page::Card, "Card", cx))
                        .child(tab(Page::Carousel, "Carousel", cx))
                        .child(tab(Page::Fab, "FAB", cx))
                        .child(tab(Page::SegmentedButton, "Segmented button", cx))
                        .child(tab(Page::Slider, "Slider", cx))
                        .child(tab(Page::Tabs, "Tabs", cx))
                        .child(tab(Page::Chip, "Chips", cx))
                        .child(tab(Page::Tooltip, "Tooltips", cx))
                        .child(tab(Page::Snackbar, "Snackbars", cx))
                        .child(tab(Page::AppBar, "App bars", cx))
                        .child(tab(Page::FloatingToolbar, "Toolbars", cx))
                        .child(tab(Page::Menu, "Menus", cx))
                        .child(tab(Page::Dialog, "Dialogs", cx))
                        .child(tab(Page::Select, "Selects", cx))
                        .child(tab(Page::TextField, "Text fields", cx))
                        .child(tab(Page::List, "Lists", cx))
                        .child(tab(Page::NavigationBar, "Navigation bar", cx))
                        .child(tab(Page::NavigationRail, "Navigation rail", cx))
                        .child(tab(Page::NavigationDrawer, "Navigation drawer", cx))
                        .child(tab(Page::BottomSheet, "Bottom sheet", cx))
                        .child(tab(Page::SideSheet, "Side sheet", cx))
                        .child(tab(Page::SearchBar, "Search bar", cx))
                        .child(tab(Page::TimeInput, "Time input", cx))
                        .child(tab(Page::TimePicker, "Time picker", cx))
                        .child(tab(Page::DatePicker, "Date picker", cx)),
                )
                .child(div().flex_1().min_h_0().child(page)),
        )
    }
}

fn run() {
    gpui_platform::application().run(|cx: &mut App| {
        example_support::load_fonts(cx);
        md3_components::init(cx);
        // 既定のテーマのうち、フォントだけを同梱のものにする。Web 版にはシステムのフォントがないため
        cx.update_md3_theme(|settings| {
            settings.fonts.brand = example_support::FONT_FAMILY.into();
            settings.fonts.plain = example_support::FONT_FAMILY.into();
        })
        .expect("changing only the fonts keeps the default settings resolvable");
        cx.open_window(WindowOptions::default(), |window, cx| {
            cx.init_md3_theme(window);
            cx.new(Gallery::new)
        })
        .expect("failed to open window");
        cx.activate(true);
    });
}

#[cfg(not(target_family = "wasm"))]
fn main() {
    run();
}

/// Web 版のエントリポイント。wasm の読み込み時に呼ばれる。
#[cfg(target_family = "wasm")]
#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn start() {
    gpui_platform::web_init();
    run();
}
