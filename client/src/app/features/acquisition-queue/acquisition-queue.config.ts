import type {
  BadgeTone,
  ListAction,
  RowAction,
  TableColumn,
  TableFilter,
} from '../../shared/components/data-table/data-table.types';
import { METHOD_LABELS } from '../../shared/components/transfer-facts/transfer-facts';

export const QUEUE_URL = '/api/acquisition/queue';
export const HISTORY_URL = '/api/acquisition/history';

/** Both lists reload when a row joins or leaves. */
export const REFRESH_ON = ['queue.updated'];

export const STATE_LABELS: Record<string, string> = {
  queued: 'acquisition_queue.state_queued',
  active: 'acquisition_queue.state_active',
  stalled: 'acquisition_queue.state_stalled',
  paused: 'acquisition_queue.state_paused',
  importing: 'acquisition_queue.state_importing',
  import_failed: 'acquisition_queue.state_import_failed',
  imported: 'acquisition_queue.state_imported',
  failed: 'acquisition_queue.state_failed',
  removed: 'acquisition_queue.state_removed',
};

const STATE_TONES: Record<string, BadgeTone> = {
  queued: 'neutral',
  active: 'info',
  stalled: 'warning',
  paused: 'ghost',
  importing: 'primary',
  import_failed: 'error',
  imported: 'success',
  failed: 'error',
  removed: 'ghost',
};


const detail: RowAction = {
  kind: 'detail',
  labelKey: 'acquisition_queue.action_info',
  titleKey: 'acquisition_queue.detail_title',
  fields: [
    { key: 'sourceTitle', labelKey: 'acquisition_queue.detail_release' },
    { key: 'quality', labelKey: 'acquisition_queue.detail_quality' },
    { key: 'size', labelKey: 'acquisition_queue.detail_size', format: 'bytes' },
    { key: 'source', labelKey: 'acquisition_queue.detail_source' },
    { key: 'method', labelKey: 'acquisition_queue.detail_method', labelKeys: METHOD_LABELS },
    { key: 'date', labelKey: 'acquisition_queue.detail_date', format: 'date' },
    { kind: 'link', key: 'infoUrl', labelKey: 'acquisition_queue.detail_link', textKey: 'acquisition_queue.detail_link_open' },
  ],
};

export const HISTORY_COLUMNS: TableColumn[] = [
  { key: 'date', labelKey: 'acquisition_queue.col_date', format: 'date' },
  {
    key: 'title',
    labelKey: 'acquisition_queue.col_title',
    linkActionId: 'table.open-media',
    subValues: [
      { key: 'quality', badges: { '*': 'ghost' } },
      { key: 'source', badges: { '*': 'neutral' } },
      { key: 'size', format: 'bytes', badges: { '*': 'ghost' } },
    ],
  },
  { key: 'method', labelKey: 'acquisition_queue.col_method', labelKeys: METHOD_LABELS, nowrap: true },
  { key: 'state', labelKey: 'acquisition_queue.col_state', labelKeys: STATE_LABELS, badges: STATE_TONES, detailField: 'statusMessage', detailTitleKey: 'acquisition_queue.detail_reason' },
];

export const HISTORY_FILTERS: TableFilter[] = [
  { kind: 'search', key: 'q', placeholderKey: 'acquisition_queue.filter_search' },
  {
    kind: 'select',
    key: 'state',
    labelKey: 'acquisition_queue.filter_state',
    options: [
      { value: '', labelKey: 'acquisition_queue.filter_all' },
      { value: 'imported', labelKey: 'acquisition_queue.state_imported' },
      { value: 'failed', labelKey: 'acquisition_queue.state_failed' },
      { value: 'removed', labelKey: 'acquisition_queue.state_removed' },
    ],
  },
];

export const HISTORY_ACTIONS: RowAction[] = [
  detail,
  {
    kind: 'proxy',
    labelKey: 'acquisition_queue.action_delete',
    method: 'DELETE',
    path: `${HISTORY_URL}/:id`,
    confirmKey: 'acquisition_queue.delete_confirm',
    tone: 'danger',
  },
];

export const HISTORY_LIST_ACTIONS: ListAction[] = [
  {
    labelKey: 'acquisition_queue.action_clear',
    method: 'DELETE',
    path: HISTORY_URL,
    confirmKey: 'acquisition_queue.clear_confirm',
  },
];
