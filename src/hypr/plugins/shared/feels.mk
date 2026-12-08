# A plugin's feels.hpp, from the shell's feels.json: set FEEL_NAMES, then include this.
FEELS_JSON = ../../../mars-shell/ui/feels.json

.DEFAULT_GOAL := all
.DELETE_ON_ERROR:

feels.hpp: $(FEELS_JSON) ../shared/feels.py ../shared/feels.mk Makefile
	python3 -I ../shared/feels.py $< $(FEEL_NAMES) > $@
