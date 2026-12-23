// @ts-check
/**
 * @extends Array<T>
 * @template T
 */
class OwnList extends Array {
  /** @return {OwnList<T>} */
  cut() { return this }
}
