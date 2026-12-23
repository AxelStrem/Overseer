// The parts of the page that are fetched only when something first needs them, so that a
// document which draws no chart and no code does not wait for the libraries that draw them.

/// A part of the page fetched by `fetchIt` the first time it is wanted. `now` is the part once it
/// is here, and null before; `load()` is a promise of it, one for everybody who asks. A fetch that
/// failed is forgotten, so the next one to ask tries again.
export const partOnDemand = (fetchIt) => {
    let now = null
    let coming = null
    return {
        get now() { return now },
        load() {
            if (!coming) {
                coming = fetchIt().then(
                    (part) => { now = part; return part },
                    (e) => { coming = null; throw e })
            }
            return coming
        },
    }
}
