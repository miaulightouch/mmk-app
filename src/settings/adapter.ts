export const adapterText = {
  'zh-TW': {
    title: '即時擷取網卡', auto: '自動偵測', refresh: '重新整理', test: '測試網卡',
    hint: '套用後，下次啟動或重試即時擷取時生效。目前的來源會繼續運作。',
    opened: '可開啟此網卡。未檢查遊戲流量。', failed: '無法確認網卡可用。請重新整理並檢查 Npcap。',
    missing: '找不到所選網卡', empty: '未列出網卡。請檢查 Npcap。',
    write: '無法儲存本機網卡偏好，請重試。', testing: '測試中…',
  },
  ja: {
    title: 'ライブキャプチャ用アダプター', auto: '自動検出', refresh: '更新', test: 'アダプターをテスト',
    hint: '適用後、次のライブキャプチャ開始時または再試行時に反映されます。現在の入力は継続します。',
    opened: 'アダプターを開けました。ゲーム通信は未確認です。', failed: '利用を確認できません。更新して Npcap を確認してください。',
    missing: '選択したアダプターが見つかりません', empty: 'アダプターがありません。Npcap を確認してください。',
    write: 'この端末に保存できません。もう一度お試しください。', testing: 'テスト中…',
  },
  en: {
    title: 'Live capture adapter', auto: 'Detect automatically', refresh: 'Refresh', test: 'Test adapter',
    hint: 'Applies the next time you start or retry live capture. The current source continues uninterrupted.',
    opened: 'Adapter opened. Game traffic was not checked.', failed: 'Could not verify this adapter. Refresh and check Npcap.',
    missing: 'Selected adapter not found', empty: 'No adapters listed. Check Npcap.',
    write: 'Could not save the adapter on this device. Try again.', testing: 'Testing…',
  },
} as const
