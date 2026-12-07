"""AT-SPI からアプリのノードに操作を送る

使い方: python3 -I act.py <アプリ名> <パス> <操作>

<パス> は dump.py が出す子の番号の列 (例: 0.2)。`-` はアプリ自身。
<操作> は dump.py の actions に出る名前 (例: click)、focus (フォーカスの要求)、scroll (表示の要求)、
set=<数値> (slider などの値の設定)、select=<始まり>,<終わり> (文字の位置で表した選択の設定。同じ位置ならカーソルの移動)。
操作を受け付けられなかった場合は終了コード 1 で終わる。
set= は AT-SPI が受け付けたかを返さないため、送れれば成功として終わる。値と選択が変わったかは dump し直して確かめる。
scroll はアプリが応じなくても成功として終わる。位置が変わったかは Component.GetExtents で確かめる
"""

import sys

import pyatspi


def main():
    name, path, action_name = sys.argv[1:4]
    apps = [app for app in pyatspi.Registry.getDesktop(0) if app and app.name == name]
    if not apps:
        sys.exit(f"application {name!r} is not registered to AT-SPI")
    if len(apps) > 1:
        sys.exit(f"{len(apps)} applications named {name!r} are registered; stop the old ones")
    acc = apps[0]
    if path != "-":
        for index in map(int, path.split(".")):
            child = acc.getChildAtIndex(index) if index < acc.childCount else None
            if child is None:
                sys.exit(f"no node at {path!r}; dump the tree again")
            acc = child
    print(f"[{acc.getRoleName()}] {acc.name!r}")
    try:
        if action_name == "focus":
            ok = acc.queryComponent().grabFocus()
        elif action_name == "scroll":
            # AT-SPI の Component.ScrollTo は、AccessKit の ScrollIntoView 操作として届く
            ok = acc.queryComponent().scrollTo(pyatspi.SCROLL_ANYWHERE)
        elif action_name.startswith("select="):
            # AT-SPI の Text の選択の設定は、AccessKit の SetTextSelection 操作として届く
            start, end = map(int, action_name.removeprefix("select=").split(","))
            text = acc.queryText()
            if text.getNSelections() > 0:
                ok = text.setSelection(0, start, end)
            else:
                ok = text.addSelection(start, end)
        elif action_name.startswith("set="):
            # AT-SPI の Value.CurrentValue の設定は、AccessKit の SetValue 操作として届く
            acc.queryValue().currentValue = float(action_name.removeprefix("set="))
            ok = True
        else:
            action = acc.queryAction()
            names = [action.getName(i) for i in range(action.nActions)]
            if action_name not in names:
                sys.exit(f"action {action_name!r} is not in {names}")
            ok = action.doAction(names.index(action_name))
    except NotImplementedError:
        sys.exit(f"the node does not support {action_name!r}")
    if not ok:
        sys.exit("rejected")
    print("sent")


main()
