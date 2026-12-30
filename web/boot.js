// Joins the engine's page host (host.js) to the game's WebGPU drawing.
// scripts/build-web puts this after host.js and the wasm-bindgen glue.

// host.js draws with a WebGL renderer of its own. The game draws itself, so
// this stands in for it.
var VERTEX_BYTES = 112;
class Renderer {
    draw() {}
    dispose() {}
}

const note = document.getElementById('note');
const canvas = document.getElementById('game');

function say(text) {
    note.textContent = text;
    note.style.display = text ? 'flex' : 'none';
}

const NO_GPU = '이 브라우저에서는 게임을 그릴 수 없어요 (WebGPU가 필요합니다).\n' +
    '최신 Chrome이나 Edge에서 열어 주세요.\n' +
    '그래도 안 되면 브라우저 설정에서 "그래픽 가속 사용"이 켜져 있는지 확인하세요.';

// A fixed resolution keeps its shape inside the window.
function layout(host) {
    const [rw, rh] = host.resolution;
    let w = window.innerWidth, h = window.innerHeight;
    if (rw) {
        const k = Math.min(w / rw, h / rh);
        w = rw * k;
        h = rh * k;
    }
    canvas.style.width = `${w}px`;
    canvas.style.height = `${h}px`;
}

async function boot() {
    if (!navigator.gpu) return say(NO_GPU);
    if (typeof DecompressionStream === 'undefined') return say(NO_GPU);
    const host = new Host({
        canvas,
        onError: error => {
            console.error(error);
            say(`게임이 멈췄어요. 새로고침(F5)해 주세요.\n${error.message || error}`);
        },
    });
    ENV = host.imports().env;

    const packed = Uint8Array.from(atob(WASM_GZIP_BASE64), c => c.charCodeAt(0));
    const stream = new Blob([packed]).stream().pipeThrough(new DecompressionStream('gzip'));
    const bytes = await new Response(stream).arrayBuffer();
    const exports = await wasmInit({module_or_path: bytes});

    try {
        await f1_prepare(canvas);
    } catch (error) {
        console.error(error);
        return say(NO_GPU);
    }

    host.arrange = function () {
        layout(this);
        const {width, height} = canvas;
        this.viewport = [0, 0, width, height];
        this.size = this.resolution[0] ? this.resolution : [width, height];
        const extent = pack(Math.min(2560, this.size[0]), Math.min(1440, this.size[1]));
        if (extent !== this.extent && this.push(UI.RESIZE, extent)) this.extent = extent;
    };
    // The game is drawn right after the update that prepared it.
    host.renderer = null;
    const step = host.step;
    host.step = function (present) {
        const go = step.call(this, present);
        if (go && present && this.size) {
            const [w, h] = this.resolution[0] ? this.resolution : [canvas.width, canvas.height];
            f1_draw(w, h);
        }
        return go;
    };
    const measure = host.measure;
    host.measure = function () {
        if (!this.resolution[0]) return measure.call(this);
        [canvas.width, canvas.height] = this.resolution;
    };

    say('');
    host.launch({exports: {
        memory: exports.memory,
        __indirect_function_table: exports.__indirect_function_table,
        engine_web_init: exports.engine_web_init,
        main: () => f1_start(),
    }});

    // host.js has no wheel; lists scroll with it.
    canvas.addEventListener('wheel', event => {
        event.preventDefault();
        const k = event.deltaMode === 1 ? 16 : event.deltaMode === 2 ? canvas.height : 1;
        host.push(UI.LOOK + 1, pack(clampInt16(event.deltaX * k), clampInt16(event.deltaY * k)));
    }, {passive: false});
    canvas.focus({preventScroll: true});
}

boot().catch(error => {
    console.error(error);
    say(`게임을 시작하지 못했어요.\n${error.message || error}`);
});
