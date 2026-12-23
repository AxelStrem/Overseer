/// Copies each part's methods onto the class they are written for, so `this` in any of them is one
/// of its instances. A name two of them define, or the class and one of them, throws: the later
/// would silently take the place of the earlier.
export function installParts(target, parts, of) {
    for (const part of parts) {
        for (const name of Object.getOwnPropertyNames(part.prototype)) {
            if (name === 'constructor') continue
            if (Object.prototype.hasOwnProperty.call(target.prototype, name)) {
                throw new Error(`${name} is defined by two parts of ${of}`)
            }
            Object.defineProperty(target.prototype, name, Object.getOwnPropertyDescriptor(part.prototype, name))
        }
    }
}
