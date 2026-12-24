/*! *****************************************************************************
Copyright (c) Microsoft Corporation. All rights reserved.
Licensed under the Apache License, Version 2.0 (the "License"); you may not use
this file except in compliance with the License. You may obtain a copy of the
License at http://www.apache.org/licenses/LICENSE-2.0

THIS CODE IS PROVIDED ON AN *AS IS* BASIS, WITHOUT WARRANTIES OR CONDITIONS OF ANY
KIND, EITHER EXPRESS OR IMPLIED, INCLUDING WITHOUT LIMITATION ANY IMPLIED
WARRANTIES OR CONDITIONS OF TITLE, FITNESS FOR A PARTICULAR PURPOSE,
MERCHANTABILITY OR NON-INFRINGEMENT.

See the Apache Version 2.0 License for specific language governing permissions
and limitations under the License.
***************************************************************************** */
// lib.es2025.*.d.ts of TypeScript, joined by assets/bundle-es2025.py

// NOTE: This is specified as what is essentially an unreachable module. All actual global declarations can be found
//       in the `declare global` section, below. This is necessary as there is currently no way to declare an `abstract`
//       member without declaring a `class`, but declaring `class Iterator<T>` globally would conflict with TypeScript's
//       general purpose `Iterator<T>` interface.
export {};

// Abstract type that allows us to mark `next` as `abstract`
declare abstract class Iterator<T, TResult = undefined, TNext = unknown> { // eslint-disable-line @typescript-eslint/no-unsafe-declaration-merging
    abstract next(value?: TNext): IteratorResult<T, TResult>;
}

// Merge all members of `IteratorObject<T>` into `Iterator<T>`
interface Iterator<T, TResult, TNext> extends globalThis.IteratorObject<T, TResult, TNext> {}

// Capture the `Iterator` constructor in a type we can use in the `extends` clause of `IteratorConstructor`.
type IteratorObjectConstructor = typeof Iterator;

declare global {
    // Global `IteratorObject<T, TReturn, TNext>` interface that can be augmented by polyfills
    interface IteratorObject<T, TReturn, TNext> {
        /**
         * Returns this iterator.
         */
        [Symbol.iterator](): IteratorObject<T, TReturn, TNext>;

        /**
         * Creates an iterator whose values are the result of applying the callback to the values from this iterator.
         * @param callbackfn A function that accepts up to two arguments to be used to transform values from the underlying iterator.
         */
        map<U>(callbackfn: (value: T, index: number) => U): IteratorObject<U, undefined, unknown>;

        /**
         * Creates an iterator whose values are those from this iterator for which the provided predicate returns true.
         * @param predicate A function that accepts up to two arguments to be used to test values from the underlying iterator.
         */
        filter<S extends T>(predicate: (value: T, index: number) => value is S): IteratorObject<S, undefined, unknown>;

        /**
         * Creates an iterator whose values are those from this iterator for which the provided predicate returns true.
         * @param predicate A function that accepts up to two arguments to be used to test values from the underlying iterator.
         */
        filter(predicate: (value: T, index: number) => unknown): IteratorObject<T, undefined, unknown>;

        /**
         * Creates an iterator whose values are the values from this iterator, stopping once the provided limit is reached.
         * @param limit The maximum number of values to yield.
         */
        take(limit: number): IteratorObject<T, undefined, unknown>;

        /**
         * Creates an iterator whose values are the values from this iterator after skipping the provided count.
         * @param count The number of values to drop.
         */
        drop(count: number): IteratorObject<T, undefined, unknown>;

        /**
         * Creates an iterator whose values are the result of applying the callback to the values from this iterator and then flattening the resulting iterators or iterables.
         * @param callback A function that accepts up to two arguments to be used to transform values from the underlying iterator into new iterators or iterables to be flattened into the result.
         */
        flatMap<U>(callback: (value: T, index: number) => Iterator<U, unknown, undefined> | Iterable<U, unknown, undefined>): IteratorObject<U, undefined, unknown>;

        /**
         * Calls the specified callback function for all the elements in this iterator. The return value of the callback function is the accumulated result, and is provided as an argument in the next call to the callback function.
         * @param callbackfn A function that accepts up to three arguments. The reduce method calls the callbackfn function one time for each element in the iterator.
         * @param initialValue If initialValue is specified, it is used as the initial value to start the accumulation. The first call to the callbackfn function provides this value as an argument instead of a value from the iterator.
         */
        reduce(callbackfn: (previousValue: T, currentValue: T, currentIndex: number) => T): T;
        reduce(callbackfn: (previousValue: T, currentValue: T, currentIndex: number) => T, initialValue: T): T;

        /**
         * Calls the specified callback function for all the elements in this iterator. The return value of the callback function is the accumulated result, and is provided as an argument in the next call to the callback function.
         * @param callbackfn A function that accepts up to three arguments. The reduce method calls the callbackfn function one time for each element in the iterator.
         * @param initialValue If initialValue is specified, it is used as the initial value to start the accumulation. The first call to the callbackfn function provides this value as an argument instead of a value from the iterator.
         */
        reduce<U>(callbackfn: (previousValue: U, currentValue: T, currentIndex: number) => U, initialValue: U): U;

        /**
         * Creates a new array from the values yielded by this iterator.
         */
        toArray(): T[];

        /**
         * Performs the specified action for each element in the iterator.
         * @param callbackfn A function that accepts up to two arguments. forEach calls the callbackfn function one time for each element in the iterator.
         */
        forEach(callbackfn: (value: T, index: number) => void): void;

        /**
         * Determines whether the specified callback function returns true for any element of this iterator.
         * @param predicate A function that accepts up to two arguments. The some method calls
         * the predicate function for each element in this iterator until the predicate returns a value
         * true, or until the end of the iterator.
         */
        some(predicate: (value: T, index: number) => unknown): boolean;

        /**
         * Determines whether all the members of this iterator satisfy the specified test.
         * @param predicate A function that accepts up to two arguments. The every method calls
         * the predicate function for each element in this iterator until the predicate returns
         * false, or until the end of this iterator.
         */
        every(predicate: (value: T, index: number) => unknown): boolean;

        /**
         * Returns the value of the first element in this iterator where predicate is true, and undefined
         * otherwise.
         * @param predicate find calls predicate once for each element of this iterator, in
         * order, until it finds one where predicate returns true. If such an element is found, find
         * immediately returns that element value. Otherwise, find returns undefined.
         */
        find<S extends T>(predicate: (value: T, index: number) => value is S): S | undefined;
        find(predicate: (value: T, index: number) => unknown): T | undefined;

        readonly [Symbol.toStringTag]: string;
    }

    // Global `IteratorConstructor` interface that can be augmented by polyfills
    interface IteratorConstructor extends IteratorObjectConstructor {
        /**
         * Creates a native iterator from an iterator or iterable object.
         * Returns its input if the input already inherits from the built-in Iterator class.
         * @param value An iterator or iterable object to convert a native iterator.
         */
        from<T>(value: Iterator<T, unknown, undefined> | Iterable<T, unknown, undefined>): IteratorObject<T, undefined, unknown>;
    }

    var Iterator: IteratorConstructor;
}

declare global {
    interface ReadonlySetLike<T> {
        /**
         * Despite its name, returns an iterator of the values in the set-like.
         */
        keys(): Iterator<T>;
        /**
         * @returns a boolean indicating whether an element with the specified value exists in the set-like or not.
         */
        has(value: T): boolean;
        /**
         * @returns the number of (unique) elements in the set-like.
         */
        readonly size: number;
    }

    interface Set<T> {
        /**
         * @returns a new Set containing all the elements in this Set and also all the elements in the argument.
         */
        union<U>(other: ReadonlySetLike<U>): Set<T | U>;
        /**
         * @returns a new Set containing all the elements which are both in this Set and in the argument.
         */
        intersection<U>(other: ReadonlySetLike<U>): Set<T & U>;
        /**
         * @returns a new Set containing all the elements in this Set which are not also in the argument.
         */
        difference<U>(other: ReadonlySetLike<U>): Set<T>;
        /**
         * @returns a new Set containing all the elements which are in either this Set or in the argument, but not in both.
         */
        symmetricDifference<U>(other: ReadonlySetLike<U>): Set<T | U>;
        /**
         * @returns a boolean indicating whether all the elements in this Set are also in the argument.
         */
        isSubsetOf(other: ReadonlySetLike<unknown>): boolean;
        /**
         * @returns a boolean indicating whether all the elements in the argument are also in this Set.
         */
        isSupersetOf(other: ReadonlySetLike<unknown>): boolean;
        /**
         * @returns a boolean indicating whether this Set has no elements in common with the argument.
         */
        isDisjointFrom(other: ReadonlySetLike<unknown>): boolean;
    }

    interface ReadonlySet<T> {
        /**
         * @returns a new Set containing all the elements in this Set and also all the elements in the argument.
         */
        union<U>(other: ReadonlySetLike<U>): Set<T | U>;
        /**
         * @returns a new Set containing all the elements which are both in this Set and in the argument.
         */
        intersection<U>(other: ReadonlySetLike<U>): Set<T & U>;
        /**
         * @returns a new Set containing all the elements in this Set which are not also in the argument.
         */
        difference<U>(other: ReadonlySetLike<U>): Set<T>;
        /**
         * @returns a new Set containing all the elements which are in either this Set or in the argument, but not in both.
         */
        symmetricDifference<U>(other: ReadonlySetLike<U>): Set<T | U>;
        /**
         * @returns a boolean indicating whether all the elements in this Set are also in the argument.
         */
        isSubsetOf(other: ReadonlySetLike<unknown>): boolean;
        /**
         * @returns a boolean indicating whether all the elements in the argument are also in this Set.
         */
        isSupersetOf(other: ReadonlySetLike<unknown>): boolean;
        /**
         * @returns a boolean indicating whether this Set has no elements in common with the argument.
         */
        isDisjointFrom(other: ReadonlySetLike<unknown>): boolean;
    }

    /**
     * A typed array of 16-bit float values. The contents are initialized to 0. If the requested number
     * of bytes could not be allocated an exception is raised.
     */
    interface Float16Array<TArrayBuffer extends ArrayBufferLike = ArrayBufferLike> {
        /**
         * The size in bytes of each element in the array.
         */
        readonly BYTES_PER_ELEMENT: number;

        /**
         * The ArrayBuffer instance referenced by the array.
         */
        readonly buffer: TArrayBuffer;

        /**
         * The length in bytes of the array.
         */
        readonly byteLength: number;

        /**
         * The offset in bytes of the array.
         */
        readonly byteOffset: number;

        /**
         * Returns the item located at the specified index.
         * @param index The zero-based index of the desired code unit. A negative index will count back from the last item.
         */
        at(index: number): number | undefined;

        /**
         * Returns the this object after copying a section of the array identified by start and end
         * to the same array starting at position target
         * @param target If target is negative, it is treated as length+target where length is the
         * length of the array.
         * @param start If start is negative, it is treated as length+start. If end is negative, it
         * is treated as length+end.
         * @param end If not specified, length of the this object is used as its default value.
         */
        copyWithin(target: number, start: number, end?: number): this;

        /**
         * Determines whether all the members of an array satisfy the specified test.
         * @param predicate A function that accepts up to three arguments. The every method calls
         * the predicate function for each element in the array until the predicate returns a value
         * which is coercible to the Boolean value false, or until the end of the array.
         * @param thisArg An object to which the this keyword can refer in the predicate function.
         * If thisArg is omitted, undefined is used as the this value.
         */
        every(predicate: (value: number, index: number, array: this) => unknown, thisArg?: any): boolean;

        /**
         * Changes all array elements from `start` to `end` index to a static `value` and returns the modified array
         * @param value value to fill array section with
         * @param start index to start filling the array at. If start is negative, it is treated as
         * length+start where length is the length of the array.
         * @param end index to stop filling the array at. If end is negative, it is treated as
         * length+end.
         */
        fill(value: number, start?: number, end?: number): this;

        /**
         * Returns the elements of an array that meet the condition specified in a callback function.
         * @param predicate A function that accepts up to three arguments. The filter method calls
         * the predicate function one time for each element in the array.
         * @param thisArg An object to which the this keyword can refer in the predicate function.
         * If thisArg is omitted, undefined is used as the this value.
         */
        filter(predicate: (value: number, index: number, array: this) => any, thisArg?: any): Float16Array<ArrayBuffer>;

        /**
         * Returns the value of the first element in the array where predicate is true, and undefined
         * otherwise.
         * @param predicate find calls predicate once for each element of the array, in ascending
         * order, until it finds one where predicate returns true. If such an element is found, find
         * immediately returns that element value. Otherwise, find returns undefined.
         * @param thisArg If provided, it will be used as the this value for each invocation of
         * predicate. If it is not provided, undefined is used instead.
         */
        find(predicate: (value: number, index: number, obj: this) => boolean, thisArg?: any): number | undefined;

        /**
         * Returns the index of the first element in the array where predicate is true, and -1
         * otherwise.
         * @param predicate find calls predicate once for each element of the array, in ascending
         * order, until it finds one where predicate returns true. If such an element is found,
         * findIndex immediately returns that element index. Otherwise, findIndex returns -1.
         * @param thisArg If provided, it will be used as the this value for each invocation of
         * predicate. If it is not provided, undefined is used instead.
         */
        findIndex(predicate: (value: number, index: number, obj: this) => boolean, thisArg?: any): number;

        /**
         * Returns the value of the last element in the array where predicate is true, and undefined
         * otherwise.
         * @param predicate findLast calls predicate once for each element of the array, in descending
         * order, until it finds one where predicate returns true. If such an element is found, findLast
         * immediately returns that element value. Otherwise, findLast returns undefined.
         * @param thisArg If provided, it will be used as the this value for each invocation of
         * predicate. If it is not provided, undefined is used instead.
         */
        findLast<S extends number>(
            predicate: (
                value: number,
                index: number,
                array: this,
            ) => value is S,
            thisArg?: any,
        ): S | undefined;
        findLast(
            predicate: (
                value: number,
                index: number,
                array: this,
            ) => unknown,
            thisArg?: any,
        ): number | undefined;

        /**
         * Returns the index of the last element in the array where predicate is true, and -1
         * otherwise.
         * @param predicate findLastIndex calls predicate once for each element of the array, in descending
         * order, until it finds one where predicate returns true. If such an element is found,
         * findLastIndex immediately returns that element index. Otherwise, findLastIndex returns -1.
         * @param thisArg If provided, it will be used as the this value for each invocation of
         * predicate. If it is not provided, undefined is used instead.
         */
        findLastIndex(
            predicate: (
                value: number,
                index: number,
                array: this,
            ) => unknown,
            thisArg?: any,
        ): number;

        /**
         * Performs the specified action for each element in an array.
         * @param callbackfn A function that accepts up to three arguments. forEach calls the
         * callbackfn function one time for each element in the array.
         * @param thisArg An object to which the this keyword can refer in the callbackfn function.
         * If thisArg is omitted, undefined is used as the this value.
         */
        forEach(callbackfn: (value: number, index: number, array: this) => void, thisArg?: any): void;

        /**
         * Determines whether an array includes a certain element, returning true or false as appropriate.
         * @param searchElement The element to search for.
         * @param fromIndex The position in this array at which to begin searching for searchElement.
         */
        includes(searchElement: number, fromIndex?: number): boolean;

        /**
         * Returns the index of the first occurrence of a value in an array.
         * @param searchElement The value to locate in the array.
         * @param fromIndex The array index at which to begin the search. If fromIndex is omitted, the
         * search starts at index 0.
         */
        indexOf(searchElement: number, fromIndex?: number): number;

        /**
         * Adds all the elements of an array separated by the specified separator string.
         * @param separator A string used to separate one element of an array from the next in the
         * resulting String. If omitted, the array elements are separated with a comma.
         */
        join(separator?: string): string;

        /**
         * Returns the index of the last occurrence of a value in an array.
         * @param searchElement The value to locate in the array.
         * @param fromIndex The array index at which to begin the search. If fromIndex is omitted, the
         * search starts at index 0.
         */
        lastIndexOf(searchElement: number, fromIndex?: number): number;

        /**
         * The length of the array.
         */
        readonly length: number;

        /**
         * Calls a defined callback function on each element of an array, and returns an array that
         * contains the results.
         * @param callbackfn A function that accepts up to three arguments. The map method calls the
         * callbackfn function one time for each element in the array.
         * @param thisArg An object to which the this keyword can refer in the callbackfn function.
         * If thisArg is omitted, undefined is used as the this value.
         */
        map(callbackfn: (value: number, index: number, array: this) => number, thisArg?: any): Float16Array<ArrayBuffer>;

        /**
         * Calls the specified callback function for all the elements in an array. The return value of
         * the callback function is the accumulated result, and is provided as an argument in the next
         * call to the callback function.
         * @param callbackfn A function that accepts up to four arguments. The reduce method calls the
         * callbackfn function one time for each element in the array.
         * @param initialValue If initialValue is specified, it is used as the initial value to start
         * the accumulation. The first call to the callbackfn function provides this value as an argument
         * instead of an array value.
         */
        reduce(callbackfn: (previousValue: number, currentValue: number, currentIndex: number, array: this) => number): number;
        reduce(callbackfn: (previousValue: number, currentValue: number, currentIndex: number, array: this) => number, initialValue: number): number;

        /**
         * Calls the specified callback function for all the elements in an array. The return value of
         * the callback function is the accumulated result, and is provided as an argument in the next
         * call to the callback function.
         * @param callbackfn A function that accepts up to four arguments. The reduce method calls the
         * callbackfn function one time for each element in the array.
         * @param initialValue If initialValue is specified, it is used as the initial value to start
         * the accumulation. The first call to the callbackfn function provides this value as an argument
         * instead of an array value.
         */
        reduce<U>(callbackfn: (previousValue: U, currentValue: number, currentIndex: number, array: this) => U, initialValue: U): U;

        /**
         * Calls the specified callback function for all the elements in an array, in descending order.
         * The return value of the callback function is the accumulated result, and is provided as an
         * argument in the next call to the callback function.
         * @param callbackfn A function that accepts up to four arguments. The reduceRight method calls
         * the callbackfn function one time for each element in the array.
         * @param initialValue If initialValue is specified, it is used as the initial value to start
         * the accumulation. The first call to the callbackfn function provides this value as an
         * argument instead of an array value.
         */
        reduceRight(callbackfn: (previousValue: number, currentValue: number, currentIndex: number, array: this) => number): number;
        reduceRight(callbackfn: (previousValue: number, currentValue: number, currentIndex: number, array: this) => number, initialValue: number): number;

        /**
         * Calls the specified callback function for all the elements in an array, in descending order.
         * The return value of the callback function is the accumulated result, and is provided as an
         * argument in the next call to the callback function.
         * @param callbackfn A function that accepts up to four arguments. The reduceRight method calls
         * the callbackfn function one time for each element in the array.
         * @param initialValue If initialValue is specified, it is used as the initial value to start
         * the accumulation. The first call to the callbackfn function provides this value as an argument
         * instead of an array value.
         */
        reduceRight<U>(callbackfn: (previousValue: U, currentValue: number, currentIndex: number, array: this) => U, initialValue: U): U;

        /**
         * Reverses the elements in an Array.
         */
        reverse(): this;

        /**
         * Sets a value or an array of values.
         * @param array A typed or untyped array of values to set.
         * @param offset The index in the current array at which the values are to be written.
         */
        set(array: ArrayLike<number>, offset?: number): void;

        /**
         * Returns a section of an array.
         * @param start The beginning of the specified portion of the array.
         * @param end The end of the specified portion of the array. This is exclusive of the element at the index 'end'.
         */
        slice(start?: number, end?: number): Float16Array<ArrayBuffer>;

        /**
         * Determines whether the specified callback function returns true for any element of an array.
         * @param predicate A function that accepts up to three arguments. The some method calls
         * the predicate function for each element in the array until the predicate returns a value
         * which is coercible to the Boolean value true, or until the end of the array.
         * @param thisArg An object to which the this keyword can refer in the predicate function.
         * If thisArg is omitted, undefined is used as the this value.
         */
        some(predicate: (value: number, index: number, array: this) => unknown, thisArg?: any): boolean;

        /**
         * Sorts an array.
         * @param compareFn Function used to determine the order of the elements. It is expected to return
         * a negative value if first argument is less than second argument, zero if they're equal and a positive
         * value otherwise. If omitted, the elements are sorted in ascending order.
         * ```ts
         * [11,2,22,1].sort((a, b) => a - b)
         * ```
         */
        sort(compareFn?: (a: number, b: number) => number): this;

        /**
         * Gets a new Float16Array view of the ArrayBuffer store for this array, referencing the elements
         * at begin, inclusive, up to end, exclusive.
         * @param begin The index of the beginning of the array.
         * @param end The index of the end of the array.
         */
        subarray(begin?: number, end?: number): Float16Array<TArrayBuffer>;

        /**
         * Converts a number to a string by using the current locale.
         */
        toLocaleString(locales?: string | string[], options?: Intl.NumberFormatOptions): string;

        /**
         * Copies the array and returns the copy with the elements in reverse order.
         */
        toReversed(): Float16Array<ArrayBuffer>;

        /**
         * Copies and sorts the array.
         * @param compareFn Function used to determine the order of the elements. It is expected to return
         * a negative value if the first argument is less than the second argument, zero if they're equal, and a positive
         * value otherwise. If omitted, the elements are sorted in ascending order.
         * ```ts
         * const myNums = Float16Array.from([11.25, 2, -22.5, 1]);
         * myNums.toSorted((a, b) => a - b) // Float16Array(4) [-22.5, 1, 2, 11.5]
         * ```
         */
        toSorted(compareFn?: (a: number, b: number) => number): Float16Array<ArrayBuffer>;

        /**
         * Returns a string representation of an array.
         */
        toString(): string;

        /** Returns the primitive value of the specified object. */
        valueOf(): this;

        /**
         * Copies the array and inserts the given number at the provided index.
         * @param index The index of the value to overwrite. If the index is
         * negative, then it replaces from the end of the array.
         * @param value The value to insert into the copied array.
         * @returns A copy of the original array with the inserted value.
         */
        with(index: number, value: number): Float16Array<ArrayBuffer>;

        [index: number]: number;

        [Symbol.iterator](): ArrayIterator<number>;

        /**
         * Returns an array of key, value pairs for every entry in the array
         */
        entries(): ArrayIterator<[number, number]>;

        /**
         * Returns an list of keys in the array
         */
        keys(): ArrayIterator<number>;

        /**
         * Returns an list of values in the array
         */
        values(): ArrayIterator<number>;

        readonly [Symbol.toStringTag]: "Float16Array";
    }

    interface Float16ArrayConstructor {
        readonly prototype: Float16Array<ArrayBufferLike>;
        new (length?: number): Float16Array<ArrayBuffer>;
        new (array: ArrayLike<number> | Iterable<number>): Float16Array<ArrayBuffer>;
        new <TArrayBuffer extends ArrayBufferLike = ArrayBuffer>(buffer: TArrayBuffer, byteOffset?: number, length?: number): Float16Array<TArrayBuffer>;
        new (buffer: ArrayBuffer, byteOffset?: number, length?: number): Float16Array<ArrayBuffer>;
        new (array: ArrayLike<number> | ArrayBuffer): Float16Array<ArrayBuffer>;

        /**
         * The size in bytes of each element in the array.
         */
        readonly BYTES_PER_ELEMENT: number;

        /**
         * Returns a new array from a set of elements.
         * @param items A set of elements to include in the new array object.
         */
        of(...items: number[]): Float16Array<ArrayBuffer>;

        /**
         * Creates an array from an array-like or iterable object.
         * @param arrayLike An array-like object to convert to an array.
         */
        from(arrayLike: ArrayLike<number>): Float16Array<ArrayBuffer>;

        /**
         * Creates an array from an array-like or iterable object.
         * @param arrayLike An array-like object to convert to an array.
         * @param mapfn A mapping function to call on every element of the array.
         * @param thisArg Value of 'this' used to invoke the mapfn.
         */
        from<T>(arrayLike: ArrayLike<T>, mapfn: (v: T, k: number) => number, thisArg?: any): Float16Array<ArrayBuffer>;

        /**
         * Creates an array from an array-like or iterable object.
         * @param elements An iterable object to convert to an array.
         */
        from(elements: Iterable<number>): Float16Array<ArrayBuffer>;

        /**
         * Creates an array from an array-like or iterable object.
         * @param elements An iterable object to convert to an array.
         * @param mapfn A mapping function to call on every element of the array.
         * @param thisArg Value of 'this' used to invoke the mapfn.
         */
        from<T>(elements: Iterable<T>, mapfn?: (v: T, k: number) => number, thisArg?: any): Float16Array<ArrayBuffer>;
    }
    var Float16Array: Float16ArrayConstructor;

    interface Math {
        /**
         * Returns the nearest half precision float representation of a number.
         * @param x A numeric expression.
         */
        f16round(x: number): number;
    }

    interface DataView<TArrayBuffer extends ArrayBufferLike> {
        /**
         * Gets the Float16 value at the specified byte offset from the start of the view. There is
         * no alignment constraint; multi-byte values may be fetched from any offset.
         * @param byteOffset The place in the buffer at which the value should be retrieved.
         * @param littleEndian If false or undefined, a big-endian value should be read.
         */
        getFloat16(byteOffset: number, littleEndian?: boolean): number;

        /**
         * Stores an Float16 value at the specified byte offset from the start of the view.
         * @param byteOffset The place in the buffer at which the value should be set.
         * @param value The value to set.
         * @param littleEndian If false or undefined, a big-endian value should be written.
         */
        setFloat16(byteOffset: number, value: number, littleEndian?: boolean): void;
    }

    namespace Intl {
        /**
         * The locale matching algorithm to use.
         *
         * [MDN](https://developer.mozilla.org/docs/Web/JavaScript/Reference/Global_Objects/Intl#Locale_negotiation).
         */
        type DurationFormatLocaleMatcher = "lookup" | "best fit";

        /**
         * The style of the formatted duration.
         *
         * [MDN](https://developer.mozilla.org/docs/Web/JavaScript/Reference/Global_Objects/Intl/DurationFormat/DurationFormat#style).
         */
        type DurationFormatStyle = "long" | "short" | "narrow" | "digital";

        /**
         * Whether to always display a unit, or only if it is non-zero.
         *
         * [MDN](https://developer.mozilla.org/docs/Web/JavaScript/Reference/Global_Objects/Intl/DurationFormat/DurationFormat#display).
         */
        type DurationFormatDisplayOption = "always" | "auto";

        /**
         * Value of the `unit` property in duration objects
         *
         * [MDN](https://developer.mozilla.org/docs/Web/JavaScript/Reference/Global_Objects/Intl/DurationFormat/format#duration).
         */
        type DurationFormatUnit =
            | "years"
            | "months"
            | "weeks"
            | "days"
            | "hours"
            | "minutes"
            | "seconds"
            | "milliseconds"
            | "microseconds"
            | "nanoseconds";

        type DurationFormatUnitSingular =
            | "year"
            | "month"
            | "week"
            | "day"
            | "hour"
            | "minute"
            | "second"
            | "millisecond"
            | "microsecond"
            | "nanosecond";

        /**
         * An object representing the relative time format in parts
         * that can be used for custom locale-aware formatting.
         *
         * [MDN](https://developer.mozilla.org/docs/Web/JavaScript/Reference/Global_Objects/Intl/DurationFormat/formatToParts).
         */
        type DurationFormatPart =
            | {
                type: "literal";
                value: string;
                unit?: DurationFormatUnitSingular;
            }
            | {
                type: Exclude<NumberFormatPartTypes, "literal">;
                value: string;
                unit: DurationFormatUnitSingular;
            };

        /**
         * An object with some or all properties of the `Intl.DurationFormat` constructor `options` parameter.
         *
         * [MDN](https://developer.mozilla.org/docs/Web/JavaScript/Reference/Global_Objects/Intl/DurationFormat/DurationFormat#parameters)
         */
        interface DurationFormatOptions {
            localeMatcher?: DurationFormatLocaleMatcher | undefined;
            numberingSystem?: string | undefined;
            style?: DurationFormatStyle | undefined;
            years?: "long" | "short" | "narrow" | undefined;
            yearsDisplay?: DurationFormatDisplayOption | undefined;
            months?: "long" | "short" | "narrow" | undefined;
            monthsDisplay?: DurationFormatDisplayOption | undefined;
            weeks?: "long" | "short" | "narrow" | undefined;
            weeksDisplay?: DurationFormatDisplayOption | undefined;
            days?: "long" | "short" | "narrow" | undefined;
            daysDisplay?: DurationFormatDisplayOption | undefined;
            hours?: "long" | "short" | "narrow" | "numeric" | "2-digit" | undefined;
            hoursDisplay?: DurationFormatDisplayOption | undefined;
            minutes?: "long" | "short" | "narrow" | "numeric" | "2-digit" | undefined;
            minutesDisplay?: DurationFormatDisplayOption | undefined;
            seconds?: "long" | "short" | "narrow" | "numeric" | "2-digit" | undefined;
            secondsDisplay?: DurationFormatDisplayOption | undefined;
            milliseconds?: "long" | "short" | "narrow" | "numeric" | undefined;
            millisecondsDisplay?: DurationFormatDisplayOption | undefined;
            microseconds?: "long" | "short" | "narrow" | "numeric" | undefined;
            microsecondsDisplay?: DurationFormatDisplayOption | undefined;
            nanoseconds?: "long" | "short" | "narrow" | "numeric" | undefined;
            nanosecondsDisplay?: DurationFormatDisplayOption | undefined;
            fractionalDigits?: 0 | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | undefined;
        }

        /**
         * The Intl.DurationFormat object enables language-sensitive duration formatting.
         *
         * [MDN](https://developer.mozilla.org/docs/Web/JavaScript/Reference/Global_Objects/Intl/DurationFormat)
         */
        interface DurationFormat {
            /**
             * @param duration The duration object to be formatted. It should include some or all of the following properties: months, weeks, days, hours, minutes, seconds, milliseconds, microseconds, nanoseconds.
             *
             * [MDN](https://developer.mozilla.org/docs/Web/JavaScript/Reference/Global_Objects/Intl/DurationFormat/format).
             */
            format(duration: Partial<Record<DurationFormatUnit, number>>): string;
            /**
             * @param duration The duration object to be formatted. It should include some or all of the following properties: months, weeks, days, hours, minutes, seconds, milliseconds, microseconds, nanoseconds.
             *
             * [MDN](https://developer.mozilla.org/docs/Web/JavaScript/Reference/Global_Objects/Intl/DurationFormat/formatToParts).
             */
            formatToParts(duration: Partial<Record<DurationFormatUnit, number>>): DurationFormatPart[];
            /**
             * [MDN](https://developer.mozilla.org/docs/Web/JavaScript/Reference/Global_Objects/Intl/DurationFormat/resolvedOptions).
             */
            resolvedOptions(): ResolvedDurationFormatOptions;
        }

        interface ResolvedDurationFormatOptions {
            locale: UnicodeBCP47LocaleIdentifier;
            numberingSystem: string;
            style: DurationFormatStyle;
            years: "long" | "short" | "narrow";
            yearsDisplay: DurationFormatDisplayOption;
            months: "long" | "short" | "narrow";
            monthsDisplay: DurationFormatDisplayOption;
            weeks: "long" | "short" | "narrow";
            weeksDisplay: DurationFormatDisplayOption;
            days: "long" | "short" | "narrow";
            daysDisplay: DurationFormatDisplayOption;
            hours: "long" | "short" | "narrow" | "numeric" | "2-digit";
            hoursDisplay: DurationFormatDisplayOption;
            minutes: "long" | "short" | "narrow" | "numeric" | "2-digit";
            minutesDisplay: DurationFormatDisplayOption;
            seconds: "long" | "short" | "narrow" | "numeric" | "2-digit";
            secondsDisplay: DurationFormatDisplayOption;
            milliseconds: "long" | "short" | "narrow" | "numeric";
            millisecondsDisplay: DurationFormatDisplayOption;
            microseconds: "long" | "short" | "narrow" | "numeric";
            microsecondsDisplay: DurationFormatDisplayOption;
            nanoseconds: "long" | "short" | "narrow" | "numeric";
            nanosecondsDisplay: DurationFormatDisplayOption;
            fractionalDigits?: 0 | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9;
        }

        const DurationFormat: {
            prototype: DurationFormat;

            /**
             * @param locales A string with a BCP 47 language tag, or an array of such strings.
             *   For the general form and interpretation of the `locales` argument, see the [Intl](https://developer.mozilla.org/docs/Web/JavaScript/Reference/Global_Objects/Intl#locale_identification_and_negotiation)
             *   page.
             *
             * @param options An object for setting up a duration format.
             *
             * [MDN](https://developer.mozilla.org/docs/Web/JavaScript/Reference/Global_Objects/Intl/DurationFormat/DurationFormat).
             */
            new (locales?: LocalesArgument, options?: DurationFormatOptions): DurationFormat;

            /**
             * Returns an array containing those of the provided locales that are supported in display names without having to fall back to the runtime's default locale.
             *
             * @param locales A string with a BCP 47 language tag, or an array of such strings.
             *   For the general form and interpretation of the `locales` argument, see the [Intl](https://developer.mozilla.org/docs/Web/JavaScript/Reference/Global_Objects/Intl#locale_identification_and_negotiation)
             *   page.
             *
             * @param options An object with a locale matcher.
             *
             * @returns An array of strings representing a subset of the given locale tags that are supported in display names without having to fall back to the runtime's default locale.
             *
             * [MDN](https://developer.mozilla.org/docs/Web/JavaScript/Reference/Global_Objects/Intl/DurationFormat/supportedLocalesOf).
             */
            supportedLocalesOf(locales?: LocalesArgument, options?: { localeMatcher?: DurationFormatLocaleMatcher; }): UnicodeBCP47LocaleIdentifier[];
        };
    }

    interface PromiseConstructor {
        /**
         * Takes a callback of any kind (returns or throws, synchronously or asynchronously) and wraps its result
         * in a Promise.
         *
         * @param callbackFn A function that is called synchronously. It can do anything: either return
         * a value, throw an error, or return a promise.
         * @param args Additional arguments, that will be passed to the callback.
         *
         * @returns A Promise that is:
         * - Already fulfilled, if the callback synchronously returns a value.
         * - Already rejected, if the callback synchronously throws an error.
         * - Asynchronously fulfilled or rejected, if the callback returns a promise.
         */
        try<T, U extends unknown[]>(callbackFn: (...args: U) => T | PromiseLike<T>, ...args: U): Promise<Awaited<T>>;
    }

    interface RegExpConstructor {
        /**
         * Escapes any RegExp syntax characters in the input string, returning a
         * new string that can be safely interpolated into a RegExp as a literal
         * string to match.
         * @example
         * ```ts
         * const regExp = new RegExp(RegExp.escape("foo.bar"));
         * regExp.test("foo.bar"); // true
         * regExp.test("foo!bar"); // false
         * ```
         */
        escape(string: string): string;
    }
}
