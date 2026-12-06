---
name: gpui-pitfalls
description: 固定版の gpui (zed@37faef81) で部品やテストを書くときに踏みやすい癖。オーバーレイの配置 (anchored・defer_draw)、on_hover、with_spring のバネ、入れ子のスクロール、`#[gpui::test]` の時間・hover・フレームを扱うときに使う
---

# gpui の癖

Cargo.toml で固定している gpui (zed@37faef81) で確かめた内容。gpui を更新したら、まだ当てはまるかを確かめる

## 配置とオーバーレイ

- `anchored()` は 1 点を基準に反転するため、アンカーの矩形の上に置き、収まらなければ下に置く配置を作れない。独自の `Element` の prepaint で位置を計算し、`window.defer_draw(element, offset, priority, None)` で手前に描く。`defer_draw` は prepaint の中でだけ呼べる
- ポップアップの大きさを親の幅に縛らずに決めるには `AnyElement::layout_as_root(size(AvailableSpace::MaxContent, AvailableSpace::MaxContent), window, cx)` を使う
- `defer_draw` は描く順を変えるだけで入力を遮らない。背後のボタンを押させないには `block_mouse_except_scroll()` を付ける
- `defer_draw` で描いた要素は、a11y ツリーではウィンドウの直下に入る
- `ScrollHandle::scroll_to_item` は、子の範囲はそのフレームの値を使うが、スクロールする箱の範囲と `overflow` はハンドルに最後に記録した値を使う。そのため、まだ箱を描いていないハンドルで箱を最初に描くフレームでは、対象の子があっても動かさずに要求を消費する。記録した子の範囲に対象の番号が無ければ要求を残す。子が 0 件のフレームでは子の範囲を記録し直さないため、最後に記録した子の範囲で判定する。最初の描画で見えない対象は、測った後のフレームで動かし直す
- `uniform_list` (項目を測る場合) と `list` (`ListSizingBehavior::Infer` など) は、1 フレームに同じ項目の `request_layout` を何度も呼ぶ。フレームごとに 1 回だけ進めたい状態は `paint` で更新する
- `Element` を import していると `div().id(..)` が `Element::id` と曖昧になる (E0061)。`InteractiveElement::id(div(), ..)` と書く

## hover

- 1 つの要素に `on_hover` を 2 回設定すると debug assert で落ちる。利用者が付けた `on_hover` と重なる場合は、同じ範囲の子の div (`absolute().inset_0()`) に付ける
- 自前のヒットボックスと `MouseMoveEvent` で hover を追うと、マウスを動かさずに配置が変わったときに古いままになる。`on_hover` は描画のたびに決め直す
- `on_hover` の既定 (`HoverListenerMode::InputModalityAware`) は、キー入力の後に false を伝える。位置だけで決めたいときは `hover_listener_mode(HoverListenerMode::InputModalityIndependent)` を使う
- `MouseExitEvent` ではマウスの位置が更新されないため、`on_hover` が伝えた false は次の描画で true に戻る
- `hover`・`group_hover` のスタイルも、キー入力の後はマウスを動かすか押すまで当たらない (`HitboxId::is_hovered` が入力の種類を見る)。hover 中に Tab でフォーカスした部品は、フォーカスのスタイルだけで描かれる

## キー入力

- `cx.intercept_keystrokes` はキーの dispatch より前に呼ばれる。中で `cx.stop_propagation()` すると、キー割り当ての操作もほかの要素のキーのリスナーも止まる。フォーカスの位置に関わらずキーを受けたいときに使う。返る `Subscription` を持っている間だけ有効

## バネとスクロール

- `elem.id(a).with_spring("x", ...)` のバネの状態は、`a` の下ではなく親の下の `"x"` に保たれる。同じ親に部品を並べると同じ名前のバネを共有し、目標を奪い合ってほとんど動かない。バネの要素に部品自身の id を付け、中の div からは id を外す (子の id はバネの id の下に入る)。テストでは部品を 2 つ並べ、片方だけ変えて確かめる
- ホイールは、カーソルの下にある `overflow_y_scroll` の領域すべてに届く (伝播は止まらない)。内側だけ動かすには内側に `.on_scroll(|_, _, cx| cx.stop_propagation())` を付ける。`on_scroll_wheel` は deprecated
- flex の列の中のスクロール領域は、`flex_1()` だけでは内容の高さまで伸びて動かないため `.min_h_0()` を足す。スクロールするページの flex の列に置いた、`overflow_hidden` で高さを固定した箱は 0 まで縮むため `flex_none()` を付ける
- 書体を指定しない文字列は `.SystemUIFont` を探して起動時に panic する。`theme.text_style(TypeScale::...)` を refine する
- `Pixels` の `PartialOrd` は `f32::total_cmp` で比べるため、`px(-0.) < px(0.)` が true になる。gpui はスクロールの位置を `-0px` に戻すことがあり、`offset.y < px(0.)` では、スクロールしていなくても「している」と判定する。`offset.y / px(1.) < 0.` のように f32 で比べる

## テスト (`#[gpui::test]`)

- `with_spring` のバネは `Instant::now()` で進むため、`advance_clock` では進まない。実時間で待って途中の位置を検査すると、負荷によって結果が変わる。終端 (十分に待った後) と、モーション低減 (`cx.set_reduce_motion(true)`) の即時反映だけを確かめる
- テスト用の platform はマウスの位置を常に (0, 0) と答える。ウィンドウがアクティブになるときと `simulate_resize` のときに、`Window::bounds_changed` がマウスの位置を (0, 0) に戻す。`activate_window()` は非同期で次の `simulate_*` の中で済むため、最初のマウス移動の直後に位置が戻る。gpui-headless の `add_test_window` は `run_until_parked` で待ってから返す
- `activate_window()` の後の再描画では、(0, 0) にある要素が hover の見た目になるが、要素の hover の状態は false のまま。そのため最初の外への移動では再描画されず、hover の見た目が残る。描画を比べるテストではウィンドウを activate しない
- テストにはフレームの供給が無く、`window.request_animation_frame()` による描き直しは起きない。測った大きさで描き直す部品は、`cx.update(|window, cx| window.simulate_next_frame(cx))` と `cx.run_until_parked()` で次のフレームを進める
- `window.painted_quads()` に SVG のアイコンは入らない (sprite として描かれ、取り出す API が無い)
- ウィンドウのルートに置いた要素はウィンドウ全体 (1920×1080) に広がる。`flex_grow_1` を持つ要素の大きさを測るときは `div().flex().items_start()` で包む
