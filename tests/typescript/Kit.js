/** @type {MLArrayOptions} */
const mlOptions = {  }
/** @type {Found} */
const found = null
/** @type {Matcher} */
const matcher = null
/** @type {Pair} */
const pair = null
/** @type {Visit} */
const visit = null
/** @type {Boxed<number>} */
const boxed = null
/** @type {Table<'a', number>} */
const table = null
const cell = table.get('a')
/** @type {Holder<number>} */
const holder = null
const held = holder.get()
const altered = holder.change(value => String(value))
const ownValue = holder.own('a')
const last = [1].lastItem()
const declared = [1].declaredItem()
KIT.join('a', 'b')
KIT.rows(['a'], ['b'])
KIT.cells('a', ['b'])
const small = KIT.Small
const changed = KIT.Changed
KIT.partly('a')
KIT.partlyArrow('a')
/** @type {KList<number>} */
const list1 = null
const sliced = list1.slice()
const spliced = list1.splice(0, 1)
const joined = list1.concat([4])
const reversed = list1.reverse()
const filled = list1.fill(0)
const copied = list1.copyWithin(0, 1)
const filtered = list1.filter(x => x > 1)
const mapped = list1.map(x => String(x))
const flatMapped = list1.flatMap(x => [String(x)])
/** @type {KTable<string, number[]>} */
const nested = null
const flattened = nested.flat()
const made = KIT.listOf([1]).slice(1)
const indexed = list1[0]
const foundItem = list1.find(x => x > 1)
list1.forEach((x, i, all) => all)
for (const each of list1) each
const cutOf = list1.slice().cut()
/** @type {KTable<number, string>} */
const kTable = null
const kSliced = kTable.slice()
const kMapped = kTable.map(x => 1)
/** @type {OwnList<number>} */
const own1 = null
const ownSliced = own1.slice()
const ownMapped = own1.flatMap(x => [String(x)])
drive({  })
drive({ mode: '' })
new Plain().turn('')
new Plain().side = ''
many({  })
speeds('')
lists({  })
drive({ m: 1 })
