// {title}, converted from SSF2 by Peptide

// how many frames it has run
var frames = self.makeInt(0);
// {fields}

// {functions}

function initialize() {
	// {publish}
	// {start}
	// {own_start}
}

function update() {
	frames.inc();
	// {update}
	// every second frame, the source's frame rate
	if (frames.get() % 2 == 1) {
		// {own_tick}
	}
}

function onTeardown() {
	// {teardown}
}
