# Shared image fixture

The two test roles report independent byte values through separate containers.
Each uses one entry point and shares the value format, validation and controls.
A second start requires an explicit stop. The value lives with the container.
