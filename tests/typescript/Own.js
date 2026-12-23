class Plain {
  /** @type {Left|Right} */
  side = ''
  /** @param {Left|Right} side */
  turn(side = '') { return side }
}
/** @param {{ mode?: Fast|Slow, size?: number }} options */
function drive(options) { return options }
