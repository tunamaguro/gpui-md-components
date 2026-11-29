use std::rc::Rc;

use gpui::{
    App, ClickEvent, Element, FocusHandle, InteractiveElement, IntoElement, MouseClickEvent,
    StatefulInteractiveElement, Styled, Window, accesskit,
};

pub(crate) trait A11yInfoWriter: 'static {
    fn write(&self, node: &mut gpui::accesskit::Node);
}

impl<F> A11yInfoWriter for F
where
    F: Fn(&mut gpui::accesskit::Node) + 'static,
{
    fn write(&self, node: &mut gpui::accesskit::Node) {
        self(node)
    }
}

pub(crate) struct A11yInfoLayer<F, E> {
    writer: F,
    inner: E,
}

impl<F, E> IntoElement for A11yInfoLayer<F, E>
where
    F: A11yInfoWriter,
    E: Element,
{
    type Element = Self;
    fn into_element(self) -> Self::Element {
        self
    }
}

impl<F, E> Element for A11yInfoLayer<F, E>
where
    F: A11yInfoWriter,
    E: Element,
{
    type RequestLayoutState = E::RequestLayoutState;
    type PrepaintState = E::PrepaintState;

    fn id(&self) -> Option<gpui::ElementId> {
        self.inner.id()
    }
    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        self.inner.source_location()
    }
    fn request_layout(
        &mut self,
        id: Option<&gpui::GlobalElementId>,
        inspector_id: Option<&gpui::InspectorElementId>,
        window: &mut gpui::Window,
        cx: &mut gpui::App,
    ) -> (gpui::LayoutId, Self::RequestLayoutState) {
        self.inner.request_layout(id, inspector_id, window, cx)
    }
    fn prepaint(
        &mut self,
        id: Option<&gpui::GlobalElementId>,
        inspector_id: Option<&gpui::InspectorElementId>,
        bounds: gpui::Bounds<gpui::Pixels>,
        request_layout: &mut Self::RequestLayoutState,
        window: &mut gpui::Window,
        cx: &mut gpui::App,
    ) -> Self::PrepaintState {
        self.inner
            .prepaint(id, inspector_id, bounds, request_layout, window, cx)
    }
    fn paint(
        &mut self,
        id: Option<&gpui::GlobalElementId>,
        inspector_id: Option<&gpui::InspectorElementId>,
        bounds: gpui::Bounds<gpui::Pixels>,
        request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut gpui::Window,
        cx: &mut gpui::App,
    ) {
        self.inner.paint(
            id,
            inspector_id,
            bounds,
            request_layout,
            prepaint,
            window,
            cx,
        );
    }
    fn a11y_role(&self) -> Option<gpui::accesskit::Role> {
        self.inner.a11y_role()
    }
    fn a11y_synthetic_children(
        &mut self,
        prepaint: &mut Self::PrepaintState,
        builder: &mut gpui::A11ySubtreeBuilder,
    ) {
        self.inner.a11y_synthetic_children(prepaint, builder);
    }
    fn write_a11y_info(&self, node: &mut gpui::accesskit::Node) {
        self.inner.write_a11y_info(node);
        self.writer.write(node);
    }
}

impl<F, E> Styled for A11yInfoLayer<F, E>
where
    F: A11yInfoWriter,
    E: Styled,
{
    fn style(&mut self) -> &mut gpui::StyleRefinement {
        self.inner.style()
    }
}

impl<F, E> gpui::ParentElement for A11yInfoLayer<F, E>
where
    F: A11yInfoWriter,
    E: gpui::ParentElement,
{
    fn extend(&mut self, elements: impl IntoIterator<Item = gpui::AnyElement>) {
        self.inner.extend(elements);
    }
}

impl<F, E> InteractiveElement for A11yInfoLayer<F, E>
where
    F: A11yInfoWriter,
    E: InteractiveElement,
{
    fn interactivity(&mut self) -> &mut gpui::Interactivity {
        self.inner.interactivity()
    }
}

impl<F, E> gpui::StatefulInteractiveElement for A11yInfoLayer<F, E>
where
    F: A11yInfoWriter,
    E: gpui::StatefulInteractiveElement,
{
}

/// 任意の [`Element`] に a11y ノードへの追加の書き込みを付ける
pub(crate) trait A11yInfoExt: Sized {
    /// `writer` は元の要素が書いた後の a11y ノードに適用される
    fn a11y_info<F: A11yInfoWriter>(self, writer: F) -> A11yInfoLayer<F, Self> {
        A11yInfoLayer {
            writer,
            inner: self,
        }
    }
}

impl<E: Element> A11yInfoExt for E {}

/// `element` のクリックと、支援技術からのクリック操作で `handler` を呼ぶ
///
/// 支援技術からのクリック操作では、`focus_handle` にフォーカスを移してから、回数 1 のマウスのクリックとして `handler` を呼ぶ。
/// そのクリックの位置 ([`ClickEvent::position`]) は要素の位置を表さない。
/// キーボードでフォーカスを移した後の操作では、フォーカスリングを表示する状態 ([`crate::is_focus_visible`]) を保つ
pub(crate) fn on_click_with_a11y<E: StatefulInteractiveElement>(
    element: E,
    focus_handle: &FocusHandle,
    handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> E {
    let handler = Rc::new(handler);
    let action = handler.clone();
    let focus_handle = focus_handle.clone();
    // gpui は支援技術のクリック操作を、受けなければノードの中央へのマウス操作として配送する。
    // スクロールで隠れた要素や手前に重なった要素には届かず、その位置の別の要素を押すため、直接受ける
    element
        .on_click(move |event, window, cx| handler(event, window, cx))
        .on_a11y_action(accesskit::Action::Click, move |_, window, cx| {
            window.focus(&focus_handle, cx);
            let mut click = MouseClickEvent::default();
            click.down.click_count = 1;
            click.up.click_count = 1;
            action(&ClickEvent::Mouse(click), window, cx);
        })
}
