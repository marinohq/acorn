# For those who type `make` out of habit: every target is a command of ./dev.
# Nothing is defined here, so the two can't drift. Options: make test ARGS=--unit
.DEFAULT_GOAL := help
.SUFFIXES:
MAKEFLAGS += --no-builtin-rules

Makefile: ;

%: FORCE
	@./dev $@ $(ARGS)

.PHONY: FORCE
FORCE: ;
