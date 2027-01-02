import SwiftUI

/// Recordings by state, and the series rules. A row opens its actions.
struct LiveRecordingsView: View {
    var onPlay: (_ mediaFileId: Int, _ mediaId: Int, _ episodeId: Int?) -> Void
    var onOpen: (_ mediaId: Int) -> Void
    var onEdit: (LiveSheet) -> Void

    @State private var acting: Recording?
    @State private var actingRule: RecordingRule?
    @State private var confirming: Confirm?
    private let store = LiveTvStore.shared

    private enum Confirm {
        case delete(Recording)
        case deleteRule(RecordingRule)
    }

    private var groups: [RecordingGroup] { RecordingGroup.of(store.recordings) }

    var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 14) {
                if store.failed && store.recordings.isEmpty && store.rules.isEmpty {
                    Text(tr("liveTv.recordings.load_error"))
                    Button(tr("common.retry")) { Task { await store.loadRecordings() } }
                } else if !store.loaded {
                    ProgressView().frame(maxWidth: .infinity)
                } else if groups.isEmpty && store.rules.isEmpty {
                    Text(tr("liveTv.recordings.empty")).foregroundStyle(.secondary)
                }
                ForEach(groups.filter { ["in_progress", "upcoming"].contains($0.id) }) { section($0) }
                if !store.rules.isEmpty {
                    heading(tr("liveTv.recordings.series"))
                    ForEach(store.rules, id: \.rowId) { ruleRow($0) }
                }
                ForEach(groups.filter { ["finished", "failed"].contains($0.id) }) { section($0) }
            }
            .padding(20)
        }
        .padding(.horizontal, -20)
        .confirmationDialog(acting?.title ?? "", isPresented: shown($acting), titleVisibility: .visible,
                            presenting: acting) { actions($0) }
        .confirmationDialog(actingRule?.title ?? "", isPresented: shown($actingRule), titleVisibility: .visible,
                            presenting: actingRule) { ruleActions($0) }
        .confirmationDialog(tr("liveTv.recordings.delete_title"), isPresented: shown($confirming),
                            titleVisibility: .visible, presenting: confirming) { confirm in
            Button(tr("common.delete"), role: .destructive) {
                Task {
                    switch confirm {
                    case .delete(let recording): await store.change { try await LiveTvAPI.delete(recording.id) }
                    case .deleteRule(let rule): await store.change { try await LiveTvAPI.deleteRule(rule.id) }
                    }
                }
            }
            Button(tr("common.cancel"), role: .cancel) {}
        }
    }

    private func shown<T>(_ value: Binding<T?>) -> Binding<Bool> {
        Binding(get: { value.wrappedValue != nil }, set: { if !$0 { value.wrappedValue = nil } })
    }

    private func heading(_ title: String) -> some View {
        Text(title).font(.title3.bold()).padding(.top, 20)
    }

    @ViewBuilder
    private func section(_ group: RecordingGroup) -> some View {
        heading(tr("liveTv.recordings.\(group.id)"))
        ForEach(group.items) { recording in
            Button { acting = recording } label: { row(recording) }
        }
    }

    private func row(_ recording: Recording) -> some View {
        HStack(spacing: 24) {
            if recording.state == "recording" {
                Image(systemName: "record.circle.fill").foregroundStyle(Color.fliks("error"))
            }
            VStack(alignment: .leading, spacing: 6) {
                Text(recording.title).font(.headline).lineLimit(1)
                let episode = LiveText.episode(season: recording.seasonNumber, episode: recording.episodeNumber,
                                               title: recording.subtitle)
                Text([episode, recording.channelName, LiveText.day(recording.startsAt), LiveText.time(recording.startsAt),
                      recording.mine ? nil : tr("liveTv.recordings.other_user")]
                    .compactMap { $0 }.joined(separator: " · "))
                    .font(.caption).opacity(0.7).lineLimit(1)
            }
            Spacer()
            if let note = note(recording) { Text(note).font(.caption).lineLimit(1) }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private func note(_ recording: Recording) -> String? {
        if recording.state == "importing" { return tr("liveTv.recordings.importing") }
        if recording.state == "failed", let reason = recording.reason { return tr("liveTv.recordings.reason.\(reason)") }
        if recording.state == "done", recording.mediaFileId == nil { return tr("liveTv.recordings.file_deleted") }
        switch recording.plan?.status {
        case "conflict": return tr("liveTv.recordings.conflict")
        case "trimmed": return tr("liveTv.recordings.trimmed")
        default: return nil
        }
    }

    @ViewBuilder
    private func actions(_ recording: Recording) -> some View {
        if recording.state == "done", let mediaId = recording.mediaId, let fileId = recording.mediaFileId {
            Button(tr("common.play")) { Task { await play(fileId, mediaId) } }
        }
        if let mediaId = recording.mediaId, recording.state != "done" || recording.mediaFileId != nil {
            Button(tr("liveTv.recordings.open")) { onOpen(mediaId) }
        }
        if recording.state == "recording", recording.can.edit, recording.padAfter < 240 {
            Button(tr("liveTv.recordings.extend")) {
                let options = RecordingOptions(padAfter: min(240, recording.padAfter + 15))
                Task { await store.change { try await LiveTvAPI.updateRecording(recording.id, options) } }
            }
        } else if recording.can.edit {
            Button(tr("liveTv.recordings.options")) { onEdit(.recording(recording)) }
        }
        if recording.can.stop {
            Button(tr("liveTv.recordings.stop")) {
                Task { await store.change { try await LiveTvAPI.stop(recording.id) } }
            }
        }
        if recording.can.retry {
            Button(tr("common.retry")) { Task { await store.change { try await LiveTvAPI.retry(recording.id) } } }
        }
        if recording.can.delete {
            Button(tr(removeLabel(recording)), role: .destructive) {
                // A finished one keeps its file; the others ask first.
                if recording.state == "done" {
                    Task { await store.change { try await LiveTvAPI.delete(recording.id) } }
                } else {
                    confirming = .delete(recording)
                }
            }
        }
        Button(tr("common.close"), role: .cancel) {}
    }

    private func removeLabel(_ recording: Recording) -> String {
        switch recording.state {
        case "done": recording.mediaFileId != nil ? "liveTv.recordings.remove_keep_file" : "liveTv.recordings.remove"
        case "failed", "recording": "common.delete"
        default: "liveTv.recordings.cancel"
        }
    }

    private func play(_ mediaFileId: Int, _ mediaId: Int) async {
        do {
            let media: Media = try await APIClient.shared.get("/api/media/\(mediaId)")
            onPlay(mediaFileId, mediaId, media.files?.first { $0.id == mediaFileId }?.episodeId)
        } catch {
            NotificationToastService.shared.show(tr("player.load_error"))
        }
    }

    private func ruleRow(_ rule: RecordingRule) -> some View {
        Button { actingRule = rule } label: {
            HStack(spacing: 24) {
                Image(systemName: rule.enabled ? "repeat.circle.fill" : "repeat.circle")
                VStack(alignment: .leading, spacing: 6) {
                    Text(rule.title).font(.headline).lineLimit(1)
                    Text([rule.anyChannel ? tr("liveTv.recordings.any_channel") : rule.channelName,
                          rule.mine ? nil : tr("liveTv.recordings.other_user")]
                        .compactMap { $0 }.joined(separator: " · "))
                        .font(.caption).opacity(0.7).lineLimit(1)
                }
                Spacer()
                Text(trp("liveTv.recordings.upcoming_count", ["count": String(rule.upcoming.count)])).font(.caption)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .opacity(rule.enabled ? 1 : 0.6)
        }
    }

    @ViewBuilder
    private func ruleActions(_ rule: RecordingRule) -> some View {
        if rule.anyChannel || rule.channelId != nil {
            Button(tr(rule.enabled ? "liveTv.recordings.disable" : "liveTv.recordings.enable")) {
                let options = RecordingOptions(enabled: !rule.enabled)
                Task { await store.change { try await LiveTvAPI.updateRule(rule.id, options) } }
            }
        }
        Button(tr("liveTv.recordings.options")) { onEdit(.rule(rule)) }
        Button(tr("common.delete"), role: .destructive) {
            if !rule.upcoming.isEmpty {
                confirming = .deleteRule(rule)
            } else {
                Task { await store.change { try await LiveTvAPI.deleteRule(rule.id) } }
            }
        }
        Button(tr("common.close"), role: .cancel) {}
    }
}

private extension RecordingRule {
    /// Rule and recording ids overlap, and a lazy stack draws one row per id.
    var rowId: String { "rule-\(id)" }
}
