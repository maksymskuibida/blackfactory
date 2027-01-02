// The app draws nothing of the whole pane when one text in it holds a control character, as a coloured line pasted into a
// ledger does. Every text from outside goes through here: such a character gets its visible sign, and nothing is dropped.

const CONTROL = /[\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f-\u009f]/g

export function visible(text: string): string {
  return text.replace(CONTROL, c => {
    const code = c.charCodeAt(0)
    if (code < 0x20) return String.fromCharCode(0x2400 + code)
    return code === 0x7f ? '\u2421' : '\ufffd'
  })
}
