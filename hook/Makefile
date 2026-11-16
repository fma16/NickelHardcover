NH_QT_MAJOR ?= 5
ifeq ($(filter $(NH_QT_MAJOR),5 6),)
$(error NH_QT_MAJOR must be 5 or 6)
endif
NICKELHOOK := $(if $(filter 6,$(NH_QT_MAJOR)),./NickelHookQt6/,./NickelHook/)
include $(NICKELHOOK)NickelHook.mk

override LIBRARY  := libhardcover.so
override SOURCES  += $(wildcard src/*.cc src/*/*.cc qrcodegen/c/qrcodegen.c res/*.svg)
override CFLAGS   += -Wall -Wextra -Werror -Wno-missing-field-initializers -fvisibility=hidden -Iqrcodegen/c
override CXXFLAGS += -Wall -Wextra -Werror -Wno-missing-field-initializers -isystemminiz -fvisibility=hidden -fvisibility-inlines-hidden -Iqrcodegen/c
override PKGCONF  += Qt$(NH_QT_MAJOR)Widgets Qt$(NH_QT_MAJOR)Network
override MOCS 	  += $(wildcard src/*.h src/**/*.h)
override QRCS     += res/nickelhardcover.qrc

PNG := $(filter %.png,$(SOURCES:%.svg=%.png))
override GENERATED += $(PNG)

res/nickelhardcover.rcc: $(PNG)

%.png: %.svg
	resvg "$<" "$@"

include $(NICKELHOOK)NickelHook.mk
