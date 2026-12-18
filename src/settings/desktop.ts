import type { Locale } from '../combat/i18n'
import type { Desktop } from './client'

export type Reminder = 'work' | 'daily' | 'weekly' | 'quest' | 'restock'

export const desktopText = {
  'zh-TW': {
    desktop: '桌面', tray: '關閉主視窗時縮到系統匣', overlay: '傷害與加工倒數覆蓋層', corner: '顯示位置',
    minimap: '覆蓋層小地圖（本人、隊友與月門）',
    topLeft: '左上', topRight: '右上', bottomLeft: '左下', bottomRight: '右下',
    work: '加工預計剩餘', workNotice: '加工預計在 1 分鐘內完成。',
    dailyNotice: '每日任務將在 1 分鐘內重置，仍有未完成或未領獎的任務。',
    weeklyNotice: '每週任務將在 1 分鐘內重置，仍有未完成或未領獎的任務。',
    restockNotice: '追蹤商品預計在 1 分鐘內自動補貨。',
    restockTitle: '本次補貨提醒', restockOff: '已關閉', restockOn: '已開啟', restockPending: '正在同步',
    restockNone: '尚未追蹤有自動補貨排程的商品', restockWait: '等待即時擷取確認本人與完整物品快照',
    restockChanged: '通知設定已從遠端變更。請核對管道與勿擾時段後重新勾選。',
    restockUncertain: '尚未確認關閉，仍可能收到通知。請重試。',
    restockFailed: '無法確認提醒狀態，請重新載入商品清單。',
    restockNote: '僅限本次即時擷取。所有追蹤商品在預定自動補貨前最後 60 秒，依通知設定的管道與勿擾時段提醒。本人資料失效或重載即關閉。',
    questNotice: '未領獎的任務即將到期，剩餘時間在 1 分鐘內。',
    reminders: '即時擷取時，於本人加工預計完成、未領獎的日週任務重置或一般任務到期前 1 分鐘內各提醒一次。勿擾期間略過，不補送。',
    local: '通知', mobile: '手機推播', inApp: '應用程式內', windows: 'Windows', onOverlay: '覆蓋層',
    quiet: '勿擾時段', start: '開始', end: '結束', different: '請選擇不同的起訖時間。',
    test: '試送通知（10 秒內切回遊戲檢視覆蓋層）', notice: '測試通知', suppressed: '勿擾中，未傳送', submitted: '已提交',
    failed: '失敗', unavailable: '無法使用', off: '關', ready: '運作中', waiting: '等待遊戲視窗', paused: '暫時隱藏',
    actual: '目前狀態', accepted: 'Windows 接受請求後，仍可能依系統設定隱藏通知。', review: '請核對上方桌面和通知設定',
  },
  ja: {
    desktop: 'デスクトップ', tray: '閉じるときにシステムトレイに格納', overlay: 'ダメージと加工タイマーの表示', corner: '表示位置',
    minimap: 'ミニマップを表示（自分・仲間・ムーンゲート）',
    topLeft: '左上', topRight: '右上', bottomLeft: '左下', bottomRight: '右下',
    work: '加工残り時間（目安）', workNotice: '加工はあと1分以内に完了する見込みです。',
    dailyNotice: 'デイリーミッションは1分以内にリセットされます。未達成または報酬未受領のミッションがあります。',
    weeklyNotice: 'ウィークリーミッションは1分以内にリセットされます。未達成または報酬未受領のミッションがあります。',
    restockNotice: '追跡商品の自動入荷は1分以内の予定です。',
    restockTitle: '今回の入荷通知', restockOff: 'オフ', restockOn: 'オン', restockPending: '同期中',
    restockNone: '自動入荷予定のある商品を追跡してください', restockWait: 'ライブ取得で本人と所持品一覧の確認待ち',
    restockChanged: '通知設定がリモートで変更されました。通知先と通知停止時間を確認して再度選択してください。',
    restockUncertain: '停止を確認できないため、通知が届くことがあります。再試行してください。',
    restockFailed: '通知状態を確認できません。商品一覧を再読込してください。',
    restockNote: '今回のライブ取得中のみ、追跡中の全商品の自動入荷予定までの最後の60秒間に、設定済みの通知先と通知停止時間に従ってお知らせします。本人情報の失効または再読込でオフになります。',
    questNotice: '報酬未受領のクエストが1分以内に期限を迎えます。',
    reminders: 'ライブ取得中、加工完了予定、報酬未受領のデイリー・ウィークリーミッションのリセット、報酬未受領のクエストの期限の各1分前から一度ずつ通知します。通知停止中の分は再送しません。',
    local: '通知', mobile: 'スマホ通知', inApp: 'アプリ内', windows: 'Windows', onOverlay: 'オーバーレイ',
    quiet: '通知しない時間帯', start: '開始', end: '終了', different: '開始と終了には異なる時刻を指定してください。',
    test: 'テスト送信（10 秒以内にゲームに戻る）', notice: 'テスト通知', suppressed: '通知停止中のため未送信', submitted: '送信済み',
    failed: '失敗', unavailable: '利用不可', off: 'オフ', ready: '動作中', waiting: 'ゲーム画面待ち', paused: '一時非表示',
    actual: '現在の状態', accepted: 'Windows が受け付けても、システム設定によって通知が表示されない場合があります。', review: '上記のデスクトップと通知の設定を確認',
  },
  en: {
    desktop: 'Desktop', tray: 'Minimize to tray on close', overlay: 'Live damage and processing overlay', corner: 'Position',
    minimap: 'Minimap overlay (you, party and moon gates)',
    topLeft: 'Top left', topRight: 'Top right', bottomLeft: 'Bottom left', bottomRight: 'Bottom right',
    work: 'Estimated processing time left', workNotice: 'Processing should finish within a minute.',
    dailyNotice: 'Daily missions reset within a minute. Some missions are unfinished or have unclaimed rewards.',
    weeklyNotice: 'Weekly missions reset within a minute. Some missions are unfinished or have unclaimed rewards.',
    restockNotice: 'Tracked products are scheduled to restock automatically within a minute.',
    restockTitle: 'Restock reminders this session', restockOff: 'Off', restockOn: 'On', restockPending: 'Syncing',
    restockNone: 'Track a product with an automatic restock schedule first', restockWait: 'Waiting for live capture to confirm you and your full inventory',
    restockChanged: 'Notification settings changed remotely. Review your channels and quiet hours before opting in again.',
    restockUncertain: 'Cancellation unconfirmed. You may still get a reminder. Please retry.',
    restockFailed: 'Could not confirm reminders. Reload the product list.',
    restockNote: 'During this live capture, get a reminder in the last 60 seconds before a scheduled automatic restock of any tracked product. Your notification channels and quiet hours apply. Reloading or losing your player data turns reminders off.',
    questNotice: 'A quest expires within a minute. Reward not received.',
    reminders: 'Live capture sends one reminder in the last minute before processing finishes, daily or weekly missions reset, or a quest expires. Mission and quest reminders require an unclaimed reward. Reminders skipped during quiet hours are never retried.',
    local: 'Notifications', mobile: 'Mobile push', inApp: 'In app', windows: 'Windows', onOverlay: 'Overlay',
    quiet: 'Do not disturb', start: 'Start', end: 'End', different: 'Choose different start and end times.',
    test: 'Send test (return to game within 10s)', notice: 'Test notification', suppressed: 'Do not disturb, skipped', submitted: 'Submitted',
    failed: 'Failed', unavailable: 'Unavailable', off: 'Off', ready: 'Active', waiting: 'Waiting for game window', paused: 'Temporarily hidden',
    actual: 'Current status', accepted: 'Windows may hide accepted notifications depending on system settings.', review: 'Review the desktop and notification settings above',
  },
} satisfies Record<Locale, Record<string, string>>

export function time(minutes: number) {
  return minutes < 0 ? '' : [Math.floor(minutes / 60), minutes % 60].map(n => String(n).padStart(2, '0')).join(':')
}

export function rebaseDesktop(previous: Desktop, edits: Desktop, next: Desktop) {
  const merged = { ...next }
  function merge<K extends keyof Desktop>(key: K) {
    if (previous[key] !== edits[key]) merged[key] = edits[key]
  }
  for (const key of Object.keys(previous) as (keyof Desktop)[]) merge(key)
  return merged
}
