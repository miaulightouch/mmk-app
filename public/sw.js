self.addEventListener('push', event => {
  const lang = self.navigator.language.slice(0,2)
  const body = { zh:'收到提醒，請查看 MMK。', ja:'MMK のお知らせをご確認ください。' }[lang] || 'Check MMK for a reminder.'
  event.waitUntil(self.registration.showNotification('MMK', { body }))
})
