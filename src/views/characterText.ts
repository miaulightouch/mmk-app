export function characterLocale(language = navigator.language) {
  switch (language.split('-')[0]) {
    case 'ja': return 'ja'
    case 'en': return 'en'
    default: return 'zh-TW'
  }
}

export const characterText = {
  'zh-TW': {
    home: '回首頁', title: '角色概況', current: '本次觀察',
    tw: '台版', jp: '日版', active: '觀察中', ended: '已結束', idle: '等待來源',
    confirmed: '已確認本人', waiting: '等待確認本人', unconfirmed: '未確認本人',
    reason: '目前還無法辨識你的角色。確認後會自動顯示位置與隊伍資訊。',
    endedReason: '來源已結束，未取得可確認本人身分的資料。',
    area: '所在區域', party: '隊伍', position: '最後觀察到的位置', time: '更新時間',
    unknown: '未知', solo: '未組隊', members: (n: number) => `${n} 人（含本人）`,
    missing: '尚未取得等級、戰力、裝備與其他角色資料。',
    temporary: '帳號未知，資料僅供本次檢視。',
  },
  ja: {
    home: 'ホームに戻る', title: 'キャラクター情報', current: '今回の記録',
    tw: '台湾版', jp: '日本版', active: '記録中', ended: '終了', idle: 'データ待ち',
    confirmed: '自分のキャラクターを確認済み', waiting: '自分のキャラクターを確認中', unconfirmed: '自分のキャラクターは未確認',
    reason: '自分のキャラクターを確認でき次第、位置とパーティーの情報が自動的に表示されます。',
    endedReason: '自分のキャラクターを確認できないまま記録が終了しました。',
    area: 'エリア', party: 'パーティー', position: '最後に確認した位置', time: '更新日時',
    unknown: '不明', solo: '未加入', members: (n: number) => `${n} 人（自分を含む）`,
    missing: 'レベル、戦闘力、装備などの情報はまだ取得できていません。',
    temporary: 'アカウントが不明のため、今回のみ閲覧できます。',
  },
  en: {
    home: 'Back to home', title: 'Character overview', current: 'This session',
    tw: 'Taiwan', jp: 'Japan', active: 'Observing', ended: 'Ended', idle: 'Waiting for a source',
    confirmed: 'Your character is confirmed', waiting: 'Waiting to identify your character', unconfirmed: 'Character unconfirmed',
    reason: 'Your position and party will appear once we can identify your character.',
    endedReason: 'The session ended before we could identify your character.',
    area: 'Area', party: 'Party', position: 'Last observed position', time: 'Updated',
    unknown: 'Unknown', solo: 'No party', members: (n: number) => `${n} (including you)`,
    missing: 'Level, combat power, equipment and other character details are unavailable.',
    temporary: 'Account unknown. These details are available only for this session.',
  },
}
