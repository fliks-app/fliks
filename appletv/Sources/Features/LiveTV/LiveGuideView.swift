import SwiftUI

/// The guide grid: one row per channel over a window of time that moves when focus pushes past its edges.
struct LiveGuideView: View {
    @Bindable var model: GuideModel
    var onSelect: (LiveChannel, LiveProgram) -> Void
    var onWatch: (Int) -> Void

    private static let channelColumn: CGFloat = 300
    private static let rowHeight: CGFloat = 96

    private struct CellKey: Hashable {
        let channel: Int
        let cell: TimeInterval
    }

    @State private var groups: [String] = []
    @State private var now = Date()
    @FocusState private var focus: CellKey?
    private let store = LiveTvStore.shared

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            header
            GeometryReader { geo in
                let timeline = geo.size.width - Self.channelColumn
                VStack(alignment: .leading, spacing: 8) {
                    ruler(timeline)
                    ScrollView {
                        LazyVStack(alignment: .leading, spacing: 8) {
                            ForEach(model.channels) { channel in
                                row(channel, timeline)
                                    .onAppear { Task { await model.reached(channel) } }
                            }
                        }
                    }
                    .focusSection()
                }
            }
            .overlay {
                if model.failed {
                    VStack(spacing: 16) {
                        Text(tr("liveTv.guide.load_error"))
                        Button(tr("common.retry")) { Task { await model.reload() } }
                    }
                } else if model.loading && model.channels.isEmpty {
                    ProgressView()
                } else if model.channels.isEmpty {
                    Text(tr("liveTv.guide.empty")).foregroundStyle(.secondary)
                }
            }
        }
        .task {
            if groups.isEmpty { groups = (try? await LiveTvAPI.groups()) ?? [] }
            if model.channels.isEmpty { await model.reload() }
            while !Task.isCancelled {
                try? await Task.sleep(for: .seconds(60))
                now = Date()
            }
        }
        .onChange(of: model.group) { _, _ in Task { await model.refilter() } }
        .onChange(of: model.favoritesOnly) { _, _ in Task { await model.refilter() } }
    }

    private var header: some View {
        HStack(spacing: 20) {
            Button { jump(-GuideWindow.length) } label: { Image(systemName: "chevron.left") }
                .accessibilityLabel(tr("liveTv.guide.jump_back"))
            Button(tr("liveTv.guide.now")) { move(to: .at(Date())) }
            Button { jump(GuideWindow.length) } label: { Image(systemName: "chevron.right") }
                .accessibilityLabel(tr("liveTv.guide.jump_forward"))
            Text(LiveText.day(model.window.start)).font(.headline)
            Spacer()
            if !groups.isEmpty {
                Picker(tr("liveTv.guide.filter_group"), selection: $model.group) {
                    Text(tr("liveTv.guide.all_groups")).tag(String?.none)
                    ForEach(groups, id: \.self) { Text(LiveChannel.groupLabel($0)).tag(String?.some($0)) }
                }
                .pickerStyle(.menu)
            }
            Button {
                model.favoritesOnly.toggle()
            } label: {
                Label(tr("liveTv.guide.favorites_only"), systemImage: model.favoritesOnly ? "star.fill" : "star")
            }
            .selectableButtonStyle(model.favoritesOnly)
        }
        .focusSection()
    }

    private func ruler(_ timeline: CGFloat) -> some View {
        HStack(spacing: 0) {
            Color.clear.frame(width: Self.channelColumn, height: 1)
            ForEach(model.window.marks, id: \.self) { mark in
                Text(LiveText.time(mark))
                    .font(.caption).foregroundStyle(.secondary)
                    .frame(width: timeline / CGFloat(model.window.marks.count), alignment: .leading)
            }
        }
    }

    private func row(_ channel: LiveChannel, _ timeline: CGFloat) -> some View {
        let cells = model.cells(channel)
        return HStack(spacing: 0) {
            HStack(spacing: 14) {
                LiveLogo(channel: channel).frame(width: 90, height: 54)
                Text(channel.name).font(.caption).lineLimit(2)
            }
            .frame(width: Self.channelColumn, height: Self.rowHeight, alignment: .leading)
            ForEach(cells) { cell in
                let width = timeline * CGFloat(cell.end.timeIntervalSince(cell.start) / GuideWindow.length)
                Button {
                    if let program = cell.program { onSelect(channel, program) } else { onWatch(channel.id) }
                } label: {
                    GuideCellLabel(cell: cell, recorded: recorded(channel, cell), onAir: cell.program?.isOn(at: now) ?? false)
                        .frame(width: max(0, width - 6), height: Self.rowHeight)
                }
                .buttonStyle(RingTileStyle())
                .padding(.horizontal, 3)
                .focused($focus, equals: CellKey(channel: channel.id, cell: cell.id))
                .onMoveCommand { direction in
                    if direction == .left, cell.id == cells.first?.id, model.window.start > GuideWindow.at(Date()).start {
                        shift(channel, by: -GuideWindow.step)
                    } else if direction == .right, cell.id == cells.last?.id {
                        shift(channel, by: GuideWindow.step)
                    }
                }
            }
        }
        .focusSection()
    }

    private func recorded(_ channel: LiveChannel, _ cell: GuideCell) -> Bool {
        guard let program = cell.program else { return false }
        return store.recording(channel: channel.id, startsAt: program.startsAt) != nil
    }

    /// Moves the window under the focused row, and focuses the first cell the move reveals.
    private func shift(_ channel: LiveChannel, by step: TimeInterval) {
        let old = model.window
        Task {
            await model.move(to: old.shifted(step))
            let cells = model.cells(channel)
            let target = step > 0 ? cells.first { $0.end > old.end } : cells.last { $0.start < old.start }
            if let target { focus = CellKey(channel: channel.id, cell: target.id) }
        }
    }

    private func jump(_ seconds: TimeInterval) { move(to: model.window.shifted(seconds)) }
    private func move(to window: GuideWindow) { Task { await model.move(to: window) } }
}

/// Focus is a fill, never a scale: the cells of a grid touch, so nothing may grow.
private struct GuideCellLabel: View {
    let cell: GuideCell
    let recorded: Bool
    let onAir: Bool
    @Environment(\.isFocused) private var focused

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack(spacing: 8) {
                if recorded { Image(systemName: "record.circle.fill").foregroundStyle(Color.fliks("error")) }
                Text(cell.program?.title ?? tr("liveTv.guide.no_program")).font(.caption.weight(.semibold)).lineLimit(1)
            }
            if let program = cell.program {
                Text(LiveText.span(program.startsAt, program.endsAt)).font(.caption2).opacity(0.7).lineLimit(1)
            }
        }
        .padding(.horizontal, 14)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .leading)
        .foregroundStyle(focused ? Color.black : Color.white)
        .background(focused ? Color.white : Color.white.opacity(onAir ? 0.22 : 0.1),
                    in: RoundedRectangle(cornerRadius: 10))
        .clipped()
    }
}
