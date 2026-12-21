.pragma library

// Looking through what a page put on screen. All of these only see visible items.

// The first item that shows `text` somewhere in its text, or null.
function findText(root, text) {
    if (root.text !== undefined && root.visible && String(root.text).indexOf(text) >= 0) return root
    for (let i = 0; i < root.children.length; i++) {
        const found = findText(root.children[i], text)
        if (found) return found
    }
    return null
}

// The first control that can be clicked whose label is exactly `text`, or null.
function findButton(root, text) {
    if (root.text === text && root.visible && root.clicked !== undefined) return root
    for (let i = 0; i < root.children.length; i++) {
        const found = findButton(root.children[i], text)
        if (found) return found
    }
    return null
}

// Every visible item for which `test(item)` is true.
function findAll(root, test, into) {
    const found = into || []
    if (root.visible && test(root)) found.push(root)
    for (let i = 0; i < root.children.length; i++) findAll(root.children[i], test, found)
    return found
}
