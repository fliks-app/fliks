import SwiftUI

/// Every visible library, opened by the rail's "more" entry; edit mode reorders and hides them.
struct LibrariesView: View {
    var onSelect: (Int) -> Void
    @Environment(AuthService.self) private var auth
    @Environment(LibraryStore.self) private var libraryStore
    @State private var editing = false

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 30) {
                HStack {
                    Text(tr("home.libraries")).font(.title2.bold())
                    Spacer()
                    Button(tr(editing ? "common.ok" : "nav.edit_library_order"),
                           systemImage: editing ? "checkmark" : "arrow.up.arrow.down") { editing.toggle() }
                        .buttonStyle(.bordered)
                }
                .focusSection()
                if editing { LibraryOrderEditor() } else {
                    ContentGrid(title: nil, items: libraryStore.visible, columns: 4) { lib in
                        LibraryTile(library: lib) { onSelect(lib.id) }
                    }
                }
            }
            .padding(.horizontal, 60)
            .padding(.vertical, 48)
        }
        .task { await libraryStore.load() }
    }
}

/// Reorder and hide the libraries, here and in Home's options.
struct LibraryOrderEditor: View {
    @Environment(AuthService.self) private var auth
    @Environment(LibraryStore.self) private var libraryStore

    private var hidden: Set<Int> { Set(auth.currentUser?.hiddenLibraryIds ?? []) }

    var body: some View {
        let all = libraryStore.all
        VStack(alignment: .leading, spacing: 10) {
            Text(tr("home_settings.libraries_hint")).font(.callout).foregroundStyle(.secondary)
            ForEach(Array(all.enumerated()), id: \.element.id) { index, lib in
                let visible = !hidden.contains(lib.id)
                SettingsRow(label: lib.name, icon: lib.symbol, tint: lib.tint, dimmed: !visible) {
                    ReorderControls(isFirst: index == 0, isLast: index == all.count - 1, visible: visible,
                                    onMoveUp: { move(all, index, by: -1) }, onMoveDown: { move(all, index, by: 1) },
                                    onToggleVisible: { setVisible(lib.id, !visible) })
                }
            }
        }
        .focusSection()
    }

    private func move(_ all: [Library], _ index: Int, by delta: Int) {
        var ids = all.map(\.id)
        ids.swapAt(index, index + delta)
        auth.setLibraryPrefs(order: ids, hidden: hidden.sorted())
    }

    private func setVisible(_ id: Int, _ visible: Bool) {
        var next = hidden
        if visible { next.remove(id) } else { next.insert(id) }
        auth.setLibraryPrefs(order: libraryStore.all.map(\.id), hidden: next.sorted())
    }
}

struct SettingsRow<Controls: View>: View {
    let label: String
    var icon: String? = nil
    var tint: Color = .white
    var dimmed = false
    @ViewBuilder var controls: () -> Controls

    var body: some View {
        HStack(spacing: 16) {
            if let icon {
                Image(systemName: icon).foregroundStyle(tint)
            }
            Text(label)
                .font(.body)
                .lineLimit(1)
                .foregroundStyle(dimmed ? Color.white.opacity(0.45) : .white)
            Spacer()
            controls()
        }
        .padding(.vertical, 10)
        .padding(.horizontal, 24)
        .background(RoundedRectangle(cornerRadius: 18).fill(Color.white.opacity(0.07)))
    }
}

struct VisibilityButton: View {
    let visible: Bool
    var action: () -> Void

    var body: some View {
        // Both states laid out, one shown: the width never changes, so the rows' controls line up.
        Button(action: action) {
            ZStack(alignment: .leading) {
                label(!visible).hidden()
                label(visible)
            }
        }
        .buttonStyle(.bordered)
    }

    private func label(_ visible: Bool) -> some View {
        visible ? Label(tr("home_settings.visible"), systemImage: "eye.fill")
            : Label(tr("home_settings.hidden"), systemImage: "eye.slash")
    }
}

/// Move up, move down and show/hide: the controls of a reorderable settings row.
struct ReorderControls: View {
    let isFirst: Bool
    let isLast: Bool
    let visible: Bool
    var onMoveUp: () -> Void
    var onMoveDown: () -> Void
    var onToggleVisible: () -> Void

    var body: some View {
        Button(action: onMoveUp) { Image(systemName: "chevron.up") }.buttonStyle(.bordered).disabled(isFirst)
        Button(action: onMoveDown) { Image(systemName: "chevron.down") }.buttonStyle(.bordered).disabled(isLast)
        VisibilityButton(visible: visible, action: onToggleVisible)
    }
}

