<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import CombatShell from '../combat/CombatShell.vue'
import { invoke } from '../remote'
import { useSettingsStore } from '../stores/settings'

const labels = {
  'zh-TW': {
    title: '日語語音', scope: '僅變更本試用包 VoiceLab 裡的台版副本。遊戲安裝檔保持原樣。',
    status: '重新檢查', apply: '將日語套用至副本', restore: '還原原語音', recover: '復原中斷作業',
    original: '未套用', applied: '已套用日語',
    pendingApply: '套用日語時中斷。復原會將副本還原為原語音。',
    pendingRestore: '還原時中斷。復原會保留已還原的索引，並還原其餘索引。',
    cleanup: '副本已使用原語音。請完成剩餘暫存檔的清理。',
    originalReadOnly: '副本已使用原語音。需要變更的索引為唯讀，無法套用日語。',
    blocked: '復原所需的檔案無法驗證或為唯讀。請保留 VoiceLab 並檢查副本與備份。',
    repaired: '副本已由外部還原，請保留現有檔案並改用全新副本。',
    unknown: '無法確認副本狀態，請保留檔案並檢查副本。',
    copied: '本次補入快取的語音數', working: '正在處理副本，請稍候…',
    game: '遊戲執行中或無法確認，已停止套用。請在遊戲關閉後重新檢查。',
    missing: '找不到配對的語音工具。請確認使用完整試用包。',
    busy: '副本使用中，請稍後重新檢查。',
    failed: '操作失敗。請保留 VoiceLab，檢查剩餘空間及副本完整性，再重新檢查。',
    manual: '手動還原', help: '首次套用後，請先關閉工具，再依 VoiceLab/README 從 original 還原並核對五個索引。保留原始 blob。請勿將副本用於遊戲或對外分享。',
  },
  ja: {
    title: '日本語音声', scope: 'この試用版の VoiceLab 内にある台湾版のコピーだけを変更します。ゲーム本体は変更しません。',
    status: '再確認', apply: 'コピーに日本語を適用', restore: '元の音声に戻す', recover: '中断した処理を復旧',
    original: '未適用', applied: '日本語を適用済み',
    pendingApply: '日本語の適用が中断されました。復旧すると元の音声に戻ります。',
    pendingRestore: '復元が中断されました。残りの索引を元に戻します。',
    cleanup: '元の音声に戻りました。復旧して残りの一時ファイルを削除してください。',
    originalReadOnly: '元の音声を使用中です。変更が必要な索引が読み取り専用のため、日本語を適用できません。',
    blocked: '復旧に必要なファイルを確認できないか、読み取り専用です。VoiceLab を保持し、コピーとバックアップを確認してください。',
    repaired: '外部で復元済みです。ファイルを確認し、新しいコピーを使用してください。',
    unknown: '状態を確認できません。ファイルを保持してください。',
    copied: '今回キャッシュに追加した音声数', working: '処理中です…',
    game: 'ゲームが起動中か、状態を確認できません。終了後に再確認してください。',
    missing: '対応する音声ツールが見つかりません。試用版のファイルを確認してください。',
    busy: '使用中です。後で再確認してください。',
    failed: '操作に失敗しました。VoiceLab を保持し、空き容量とコピーを確認してください。',
    manual: '手動で復元', help: '初回適用後はツールを閉じ、VoiceLab/README に従って original から索引を5つ復元し、照合してください。元の blob は残し、コピーをゲームに使ったり共有したりしないでください。',
  },
  en: {
    title: 'Japanese voices', scope: 'Only the Taiwan client copy in this package’s VoiceLab folder will change. Your game installation stays untouched.',
    status: 'Check again', apply: 'Apply Japanese to copy', restore: 'Restore original voices', recover: 'Recover interrupted operation',
    original: 'Original voices', applied: 'Japanese applied',
    pendingApply: 'Applying Japanese was interrupted. Recover to return to the original voices.',
    pendingRestore: 'Restoring the original voices was interrupted. Recover to restore the remaining indexes.',
    cleanup: 'Cleanup was interrupted. The original voices are in place. Recover to finish cleanup.',
    originalReadOnly: 'The copy uses the original voices. A read-only index prevents applying Japanese.',
    blocked: 'Files needed for recovery could not be verified or are read-only. Keep VoiceLab intact and check the copy and backups.',
    repaired: 'Restored externally. Keep these files and use a fresh copy.',
    unknown: 'Cannot verify the copy. Preserve the files for inspection.',
    copied: 'Voices added to cache', working: 'Working on the copy…',
    game: 'The game may be running. Check again when it is closed.',
    missing: 'Matching voice tool unavailable. Check that the trial package is complete.',
    busy: 'Copy in use. Check again later.',
    failed: 'Operation failed. Keep VoiceLab intact. Check the copy and free disk space, then retry.',
    manual: 'Manual restore', help: 'After the first application, close the tool and follow VoiceLab/README to restore and verify all five indexes from original. Keep the original blobs. Keep the copy private and separate from the game.',
  },
}

type Action = 'status' | 'apply' | 'restore' | 'recover'
type Report = { state: 'original' | 'originalReadOnly' | 'applied' | 'pendingApply' | 'pendingRestore' | 'cleanup' | 'blocked' | 'repaired' | 'unknown', copied: number }
const settings = useSettingsStore()
const text = computed(() => labels[settings.locale])
const report = ref<Report>()
const error = ref<'game' | 'busy' | 'missing' | 'failed'>()
const working = ref(false)
const action = computed(() => {
  switch (report.value?.state) {
    case 'original': return 'apply'
    case 'applied': return 'restore'
    case 'pendingApply':
    case 'pendingRestore':
    case 'cleanup': return 'recover'
    default: return undefined
  }
})
const applied = ref(false)
async function run(action: Action) {
  if (working.value) return
  working.value = true
  error.value = undefined
  report.value = undefined
  try {
    report.value = await invoke<Report>('voice_copy', { action })
    applied.value = action === 'apply' && report.value.state === 'applied'
  } catch (e) {
    error.value = e === 'game' || e === 'busy' || e === 'missing' ? e : 'failed'
  } finally {
    working.value = false
  }
}
onMounted(() => void run('status'))
</script>

<template>
  <CombatShell settings>
    <section class="voice">
      <small>VoiceLab · JP → TW</small>
      <h1>{{ text.title }}</h1>
      <p>{{ text.scope }}</p>
      <div class="panel">
        <p v-if="error" role="alert">{{ text[error] }}</p>
        <p v-else role="status">
          {{ report ? text[report.state] : text.working }}
          <span v-if="report && applied"> · {{ text.copied }} {{ report.copied }}</span>
        </p>
        <div class="actions">
          <button v-if="action" :data-action="action" @click="run(action)">{{ text[action] }}</button>
          <button data-action="status" :disabled="working" @click="run('status')">{{ text.status }}</button>
        </div>
      </div>
      <details><summary>{{ text.manual }}</summary><p>{{ text.help }}</p></details>
    </section>
  </CombatShell>
</template>

<style scoped>
.voice { width: min(100%, 660px); margin: 4vh auto; padding: 0 16px; line-height: 1.65 }
small { color: #facc15; letter-spacing: .08em }
h1 { font-size: 1.55em; font-weight: 600; margin: 5px 0 }
.voice > p, details p { color: #d6d3d1 }
.panel { background: #1c1917; border: 1px solid #44403c; border-radius: 10px; margin: 20px 0; padding: 18px }
[role=status] { font-weight: 600 }
[role=alert] { color: #fcd34d }
.actions { display: flex; flex-wrap: wrap; gap: 10px; margin-top: 14px }
button { padding: 7px 14px; border-radius: 6px; background: #44403c }
.voice button:not([data-action=status]) { background: #facc15; color: #1c1917; font-weight: 600 }
summary { cursor: pointer; color: #fde68a }
</style>
