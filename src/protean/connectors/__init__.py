"""The folder of connectors: one folder for each connector, with its four parts (the shell, the instructions, the code
and the default limits), its dry scenarios and its tests' code beside it.

The core finds a connector by a list of this folder (`protean.graph.connectors.names`) and never imports one by name. A
connector is on when its folder exists and the operator profile names it under `connectors.<name>`. A delete of its
folder leaves the core with no word about it.
"""
