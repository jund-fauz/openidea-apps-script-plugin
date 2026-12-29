/**
 * @typedef {Object} Found
 * @property {string} name
 * @property {number} [count=1]
 */

/** @typedef {{ id: number, note?: string, after?: function, size?: Small|Large }} Entry */
/** @typedef {function(string, number=): boolean} Matcher */
/** @typedef {[number, string?]} Pair */
/**
 * @callback Visit
 * @param {Entry} entry
 * @param {Narrow|Wide} how
 * @return {boolean}
 */
/**
 * @template Item
 * @typedef {{ item: Item }} Boxed
 */

/**
 * @template {string} [K=string]
 * @template V the item
 */
class Table {
  /**
   * @param {K} key
   * @return {V}
   */
  get(key) { return this[key] }
}

/** @template T the item */
class Holder {
  /** @return {T} */
  get() { return this.item }
  /**
   * @template T
   * @template U
   * @param {function(T, number): U} callback
   * @return {Holder<U>}
   */
  change(callback) { return this }
  /**
   * @template T
   * @param {T} other
   * @return {T}
   */
  own(other) { return other }
}

/**
 * A list.
 * @extends Array<T>
 * @template T
 */
class KList extends Array {
  /** @return {KList<T>} */
  cut() { return this }
  /** @return {T} */
  reverse() { return this[0] }
}

/**
 * @extends {Array<V>}
 * @template {string|number} [K=string]
 * @template V
 */
class KTable extends Array {}

/**
 * @template T
 * @param {T[]} items
 * @return {KList<T>}
 */
function listOf(items) { return KList.from(items) }

Array.prototype.lastItem = function () { return this[this.length - 1] }
Array.prototype.declaredItem = function () { return this[0] }

/** @param {string} names */
function join(...names) { return names }
/** @param {string[]} rows */
function rows(...rows) { return rows }
/** @param {string[]} cells */
function cells(...cells) { return cells.flat() }

var Small = 'SMALL', Large = 'LARGE'
var Changed = 'A'
function change() { Changed = 'B' }

/** @param {string} first */
function partly(first, second, ...others) { return second }
/** @param {string} first */
var partlyArrow = (first, second) => second

// as bundled packages such as big.js do
;(function (root) {
  if (typeof module !== 'undefined' && module.exports) module.exports = root
  else if (typeof exports !== 'undefined') exports.root = root
})(this)
