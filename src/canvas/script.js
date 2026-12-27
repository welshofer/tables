(function (host, scriptArgs) {
    "use strict";
    delete globalThis.__tablesCall;
    function tool(name, args = {}) {
        name = String(name);
        if (name.includes("\0")) throw new Error("A tool’s name can’t contain a null character.");
        if (!args || typeof args !== "object" || Array.isArray(args))
            throw new Error("The tool’s arguments must be a JSON object.");
        const json = JSON.stringify(args);
        if (json === undefined) throw new Error("The tool’s arguments must be a JSON object.");
        return JSON.parse(host(name, json));
    }
    function print(...values) {
        const text = values.map(v => v !== null && typeof v === "object" ? JSON.stringify(v) : String(v)).join(" ");
        tool("print", {text: text + "\n"});
    }
    const same = (a, b) => a.toLowerCase() === String(b).trim().toLowerCase();
    const letter = col => {
        let text = "";
        do { text = String.fromCharCode(65 + col % 26) + text; col = Math.floor(col / 26) - 1; } while (col >= 0);
        return text;
    };
    function bounds(address) {
        const m = String(address).trim().toUpperCase().match(/^\$?([A-Z]{1,3})\$?([1-9]\d*)(?::\$?([A-Z]{1,3})\$?([1-9]\d*))?$/);
        if (!m) throw new Error(`“${address}” isn’t a range. Use one like A1:D20.`);
        const col = s => [...s].reduce((n, c) => n * 26 + c.charCodeAt(0) - 64, 0) - 1;
        const [a, b, c, d] = [col(m[1]), Number(m[2]), col(m[3] || m[1]), Number(m[4] || m[2])];
        return {start: letter(Math.min(a, c)) + Math.min(b, d), col: Math.min(a, c), row: Math.min(b, d), cols: Math.abs(c - a) + 1, rows: Math.abs(d - b) + 1};
    }
    function read(table, range, plain = true) {
        // At once, so that nobody can change the table between two parts of it.
        const args = {table, plain, all: true};
        if (range !== undefined) args.range = range;
        return tool("read_table", args);
    }
    function headings(data) {
        const names = data.headings || Array(bounds(data.size).cols).fill("");
        let keys = names.map((name, i) => name && names.indexOf(name) === names.lastIndexOf(name) ? name : letter(i));
        while (new Set(keys).size < keys.length) {
            const old = keys;
            keys = old.map((key, i) => old.indexOf(key) === old.lastIndexOf(key) ? key : letter(i));
        }
        return keys;
    }
    function cells(rows) {
        if (!Array.isArray(rows) || !rows.every(row => Array.isArray(row) && row.every(v =>
            v === null || typeof v === "string" || typeof v === "boolean" || typeof v === "number" && Number.isFinite(v))))
            throw new Error("Give rows of cells: text, numbers, true, false or null.");
        return rows;
    }
    function fixed() {
        throw new Error("Set value or values. What shows and what was typed can only be read.");
    }
    class Cells {
        constructor(table, address, single) {
            this.table = table;
            this.address = String(address).trim();
            this.bounds = bounds(address);
            if (single && (this.bounds.cols !== 1 || this.bounds.rows !== 1))
                throw new Error(`“${address}” isn’t a cell. Use one like B2.`);
        }
        get values() { return read(this.table, this.address).rows; }
        set values(rows) {
            cells(rows);
            if (rows.length > this.bounds.rows || rows.some(row => row.length > this.bounds.cols))
                throw new Error("The cells don’t fit in this range.");
            let current = [];
            try { current = this.values; }
            // A write can grow the table beyond the cells that can be read.
            catch (error) { if (!error.message.includes("only has the cells ")) throw error; }
            const same = (v, r, c) => v === current[r]?.[c];
            if (rows.every((row, r) => row.every((v, c) => same(v, r, c)))) return;
            // An empty cell is sent as well, or a formula of the rows above could go on into it. ""
            // can be what a formula came to.
            rows = rows.map((row, r) => row.map((v, c) => v === null ? "" : same(v, r, c) ? null : v));
            tool("write_cells", {table: this.table, start: this.bounds.start, rows});
        }
        get inputs() {
            const data = read(this.table, this.address, false);
            const {col, row} = this.bounds;
            return data.rows.map((values, r) => values.map((text, c) => data.inputs?.[letter(col + c) + (row + r)] ?? text));
        }
        set inputs(rows) { fixed(); }
        get value() { return this.values[0]?.[0] ?? null; }
        set value(value) { this.values = [[value]]; }
        get text() { return read(this.table, this.address, false).rows[0]?.[0] ?? ""; }
        set text(text) { fixed(); }
        get input() { return this.inputs[0]?.[0] ?? ""; }
        set input(text) { fixed(); }
    }
    class Table {
        constructor(data) { this.id = data.id; this.name = data.name; }
        get size() {
            const table = listing().flatMap(c => c.tables).find(t => t.id === this.id);
            if (!table) throw new Error(`There is no table named “${this.name}”.`);
            return table.size;
        }
        cell(address) { return new Cells(this.id, address, true); }
        range(address) { return new Cells(this.id, address, false); }
        get rows() {
            const data = read(this.id);
            const keys = headings(data);
            const count = bounds(data.size).rows;
            while (data.rows.length < count) data.rows.push([]);
            return data.rows.slice(data.header_row ? 1 : 0, data.footer_row ? -1 : undefined)
                .map(row => Object.fromEntries(keys.map((key, i) => [key, row[i] ?? null])));
        }
        add(rows) {
            if (!Array.isArray(rows)) {
                if (!rows || typeof rows !== "object") throw new Error("Give a row by its headings, or a list of rows.");
                const keys = headings(read(this.id, "A1"));
                for (const key of Object.keys(rows))
                    if (!keys.includes(key)) throw new Error(`“${this.name}” has no heading named “${key}”.`);
                rows = [keys.map(key => Object.hasOwn(rows, key) ? rows[key] : "")];
            }
            return tool("add_rows", {table: this.id, rows: cells(rows).map(row => row.map(v => v ?? ""))});
        }
    }
    class Canvas {
        constructor(data) { Object.assign(this, data); }
        table(name) {
            const canvas = listing().find(c => c.id === this.id);
            const table = canvas?.tables.find(t => t.id === name)
                || canvas?.tables.find(t => same(t.name, name));
            if (!table) throw new Error(`There is no table named “${name}”.`);
            return new Table(table);
        }
        addTable(name, rows = [], options = {}) {
            return new Table(tool("create_table", {canvas: this.id, name, rows: cells(rows),
                header_row: options.header ?? true, footer_row: options.footer ?? false}));
        }
    }
    function listing() { return tool("list_canvases").canvases.map(c => new Canvas(c)); }
    function canvasNamed(name) {
        const all = listing();
        const exact = all.find(c => c.id === name);
        if (exact) return exact;
        const matches = all.filter(c => same(c.name, name));
        if (matches.length > 1) throw new Error(`Several canvases are named “${name}”. Use an id.`);
        if (!matches.length) throw new Error(`There is no canvas named “${name}”.`);
        return matches[0];
    }
    Object.assign(globalThis, {print, tool, canvasNamed, args: Object.freeze(scriptArgs)});
    Object.defineProperties(globalThis, {
        canvases: {get: listing},
        canvas: {get() {
            const open = listing().find(c => c.open);
            if (!open) throw new Error("There is no open canvas.");
            return open;
        }}
    });
})
