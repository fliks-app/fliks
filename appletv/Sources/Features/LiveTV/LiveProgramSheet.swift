import SwiftUI

/// One airing: what it is, watching its channel, recording it or its series.
struct LiveProgramSheet: View {
    let channel: LiveChannel
    let program: LiveProgram
    var onWatch: () -> Void

    @State private var options = RecordingOptions()
    @State private var showingOptions = false
    @State private var busy = false
    @Environment(\.dismiss) private var dismiss
    private let store = LiveTvStore.shared

    private var recording: Recording? { store.recording(channel: channel.id, startsAt: program.startsAt) }
    private var rule: RecordingRule? { store.rule(channel: channel.id, title: program.title) }
    /// The caller's planned recording of this airing: the server takes no new padding once it runs.
    private var editable: Recording? {
        recording.flatMap { $0.mine && $0.state == "scheduled" && $0.can.edit ? $0 : nil }
    }

    var body: some View {
        LiveSheetFrame(title: program.title) {
            Text([channel.name, LiveText.day(program.startsAt), LiveText.span(program.startsAt, program.endsAt)]
                .joined(separator: " · "))
                .foregroundStyle(.secondary)
            if let label = LiveText.episode(season: program.seasonNumber, episode: program.episodeNumber,
                                            title: program.subtitle) {
                Text(label).font(.headline)
            }
            if let text = program.description, !text.isEmpty { Text(text).lineLimit(6) }
            if recording?.plan?.status == "conflict" {
                Text(tr("liveTv.recordings.conflict")).foregroundStyle(Color.fliks("warning"))
            }
            HStack(spacing: 24) {
                Button(tr("liveTv.watch"), action: onWatch)
                if store.canRecord, program.endsAt > Date() {
                    recordButtons
                }
            }
            .disabled(busy)
            if showingOptions {
                RecordingOptionsForm(options: $options, editingOnly: recording != nil,
                                     newFlag: store.recordingStatus?.newFlag ?? false)
                if let editable {
                    Button(tr("common.save")) {
                        act { await store.change { try await LiveTvAPI.updateRecording(editable.id, options) } }
                    }
                }
            }
        }
        .onAppear {
            if let recording { options = RecordingOptions(padBefore: recording.padBefore, padAfter: recording.padAfter) }
        }
    }

    @ViewBuilder
    private var recordButtons: some View {
        let offer = store.offer(channel, startsAt: program.startsAt)
        Button(tr(offer.labelKey)) {
            if case .cancel(let recording) = offer {
                remove { await store.cancel(recording) }
            } else {
                act { await store.record(channel.id, startsAt: program.startsAt, options: options) }
            }
        }
        .disabled(!offer.enabled)
        if let rule {
            Button(tr("liveTv.recordings.cancel_series")) {
                remove { await store.deleteRule(rule) }
            }
        } else {
            Button(tr("liveTv.recordings.record_series")) {
                act { await store.recordSeries(channel.id, startsAt: program.startsAt, options: options) }
            }
            .disabled(store.libraryState(channel) != "ok")
        }
        if offer == .record || editable != nil {
            Button(tr("liveTv.recordings.options")) { showingOptions.toggle() }
        }
    }

    /// The sheet stays when the user backs out.
    private func remove(_ change: @escaping () async -> Bool) {
        busy = true
        Task {
            let removed = await change()
            busy = false
            if removed { dismiss() }
        }
    }

    private func act(_ change: @escaping () async -> Void) {
        busy = true
        Task {
            await change()
            busy = false
            dismiss()
        }
    }
}

/// Padding of one planned recording.
struct LivePaddingSheet: View {
    let recording: Recording
    @State private var options = RecordingOptions()
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        LiveSheetFrame(title: recording.title) {
            RecordingOptionsForm(options: $options, editingOnly: true, newFlag: false)
            Button(tr("common.save")) {
                Task {
                    await LiveTvStore.shared.change { try await LiveTvAPI.updateRecording(recording.id, options) }
                    dismiss()
                }
            }
        }
        .onAppear { options = RecordingOptions(padBefore: recording.padBefore, padAfter: recording.padAfter) }
    }
}

/// Options of a series rule.
struct LiveRuleSheet: View {
    let rule: RecordingRule
    @State private var options = RecordingOptions()
    @Environment(\.dismiss) private var dismiss
    private let store = LiveTvStore.shared

    var body: some View {
        LiveSheetFrame(title: rule.title) {
            RecordingOptionsForm(options: $options, editingOnly: false, editingRule: true,
                                 newFlag: store.recordingStatus?.newFlag ?? false)
            Button(tr("common.save")) {
                var sent = options
                sent.keepAll = sent.keepLast == nil
                Task {
                    await store.change { try await LiveTvAPI.updateRule(rule.id, sent) }
                    dismiss()
                }
            }
        }
        .onAppear {
            options = RecordingOptions(padBefore: rule.padBefore, padAfter: rule.padAfter, anyChannel: rule.anyChannel,
                                       newOnly: rule.newOnly, keepLast: rule.keepLast, deleteWatched: rule.deleteWatched)
        }
    }
}

private struct LiveSheetFrame<Content: View>: View {
    let title: String
    @ViewBuilder var content: () -> Content

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 28) {
                Text(title).font(.title2.bold())
                content()
            }
            .frame(maxWidth: 1200, alignment: .leading)
            .frame(maxWidth: .infinity)
            .padding(80)
        }
        .background(.regularMaterial)
    }
}

/// The web's recording options as tvOS menus; an unset one keeps the server's default.
private struct RecordingOptionsForm: View {
    @Binding var options: RecordingOptions
    /// A planned airing: only its padding can change.
    let editingOnly: Bool
    var editingRule = false
    let newFlag: Bool

    private static let paddings = [0, 1, 2, 5, 10, 15, 30, 45, 60, 90, 120, 180, 240]

    var body: some View {
        VStack(alignment: .leading, spacing: 20) {
            if !editingOnly && !editingRule {
                picker("liveTv.recordings.type", $options.mediaType) {
                    Text(tr("liveTv.recordings.type_auto")).tag(String?.none)
                    Text(tr("liveTv.recordings.type_series")).tag(String?.some("series"))
                    Text(tr("liveTv.recordings.type_movie")).tag(String?.some("movie"))
                }
            }
            padding("liveTv.recordings.pad_before", $options.padBefore)
            padding("liveTv.recordings.pad_after", $options.padAfter)
            if !editingOnly {
                Text(tr("liveTv.recordings.series_options")).font(.headline)
                Toggle(tr("liveTv.recordings.any_channel"), isOn: flag(\.anyChannel))
                if newFlag { Toggle(tr("liveTv.recordings.new_only"), isOn: flag(\.newOnly)) }
                picker("liveTv.recordings.keep_last", $options.keepLast) {
                    Text(tr("liveTv.recordings.keep_all")).tag(Int?.none)
                    ForEach(choices([1, 2, 3, 5, 10, 20], with: options.keepLast), id: \.self) { Text("\($0)").tag(Int?.some($0)) }
                }
                Toggle(tr("liveTv.recordings.delete_watched"), isOn: flag(\.deleteWatched))
            }
        }
    }

    private func picker<Value: Hashable, Rows: View>(_ key: String, _ value: Binding<Value>,
                                                     @ViewBuilder rows: () -> Rows) -> some View {
        // A tvOS menu picker shows its value only.
        HStack(spacing: 24) {
            Text(tr(key)).frame(width: 420, alignment: .leading)
            Picker(tr(key), selection: value, content: rows).pickerStyle(.menu)
        }
    }

    private func padding(_ key: String, _ value: Binding<Int?>) -> some View {
        picker(key, value) {
            if value.wrappedValue == nil { Text(tr("liveTv.recordings.type_auto")).tag(Int?.none) }
            ForEach(choices(Self.paddings, with: value.wrappedValue), id: \.self) {
                Text("\($0) \(tr("common.min"))").tag(Int?.some($0))
            }
        }
    }

    /// A value set elsewhere stays selectable.
    private func choices(_ base: [Int], with value: Int?) -> [Int] {
        guard let value, !base.contains(value) else { return base }
        return (base + [value]).sorted()
    }

    private func flag(_ key: WritableKeyPath<RecordingOptions, Bool?>) -> Binding<Bool> {
        Binding(get: { options[keyPath: key] ?? false }, set: { options[keyPath: key] = $0 })
    }
}
