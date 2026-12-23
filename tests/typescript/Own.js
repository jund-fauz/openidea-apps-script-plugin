class Plain {
  /** @type {Left|Right} */
  side = ''
  /** @param {Left|Right} side */
  turn(side = '') { return side }
}
/** @param {{ mode?: Fast|Slow, size?: number }} options */
function drive(options) { return options }
/** @param {{ mode?: Fast|Slow }} items */
function many(...items) { return items }
/** @param {Fast|Slow} speeds */
function speeds(...speeds) { return speeds }
/** @param {{ mode?: Fast|Slow }[]} items */
function lists(...items) { return items }
